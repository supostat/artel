mod client_after_a_while;
mod daemon_stage;
mod journal_in_the_past;
mod task_client;
mod task_stage;

use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use artel_proto::{
    CopyScript, Event, EventKind, OperatorClient, ReviewRemark, TaskAddress, TaskOutcome,
};
use client_after_a_while::{
    client_after_seconds_without_the_daemon, client_of_the_stopped_daemon_started_after,
};
use daemon_stage::{Place, git, write};
use jiff::{SignedDuration, Timestamp};
use task_client::{client_with_the_project, created_task, refusal_of, soon};
use task_stage::{PROJECT, TASK_TITLE, TaskStage, events_named, wait_until};

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const ONE_DAY: &str = "[worktree]\nkeep_days = 1\n";
const THIRTY_DAYS: &str = "[worktree]\nkeep_days = 30\n";
const NO_TERM: &str = "";

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const SECONDS_LEFT_AT_THE_START: i64 = 8;

const PAUSE_THAT_SHOWS_A_RESTING_DAEMON: Duration = Duration::from_millis(500);

const GIT_THAT_HOLDS_REMOVALS: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *" worktree remove "*)
    touch "$stage/removal-is-held"
    until test -f "$stage/removal-may-go-on"; do sleep 0.05; done
    ;;
esac
exec git "$@"
"#;

const GIT_THAT_IS_SLOW_TO_REPORT_REMOVALS: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *" worktree remove "*)
    git "$@"
    touch "$stage/removal-is-held"
    until test -f "$stage/removal-may-go-on"; do sleep 0.05; done
    ;;
  *) exec git "$@" ;;
esac
"#;

const GIT_THAT_COUNTS_ITS_CALLS: &str = r#"echo call >> "$(dirname "$(dirname "$0")")/calls-of-git"
PATH=${PATH#*:}
export PATH
exec git "$@"
"#;

const GIT_DURING_WHOSE_ANSWER_THE_KEY_IS_WRITTEN: &str = r#"stage=$(dirname "$(dirname "$0")")
PATH=${PATH#*:}
export PATH
case "$*" in
  *"cat-file --batch")
    printf '[worktree]\nkeep_days = 1\n' > "$stage/data/projects/web/config.toml"
    ;;
esac
exec git "$@"
"#;

#[derive(Debug, PartialEq, Eq)]
struct RemovedCopy {
    task: u64,
    directory: PathBuf,
    after_days: Option<u64>,
    checkpoint: Option<String>,
}

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    stage
}

fn directory_of_the_copy(stage: &TaskStage, project: &str, task: u64) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(project)
        .join("worktrees")
        .join(format!("{project}-{task}"))
}

fn copy_of(stage: &TaskStage, task: u64) -> PathBuf {
    directory_of_the_copy(stage, PROJECT, task)
}

fn branch_of(task: u64) -> String {
    format!("task/{task}-add-the-cursor")
}

fn checkpoint_of(task: u64) -> String {
    format!("refs/checkpoints/{task}/before-removal")
}

fn removed_after_a_day(stage: &TaskStage, task: u64, checkpoint: Option<String>) -> RemovedCopy {
    RemovedCopy {
        task,
        directory: copy_of(stage, task),
        after_days: Some(1),
        checkpoint,
    }
}

fn wait_for_the_teardown_of(stage: &TaskStage, task: &TaskAddress) {
    wait_until("the teardown of the copy", || {
        stage.events_of(&task.project).iter().any(|event| {
            event.occurrence.task == Some(task.task)
                && matches!(
                    event.occurrence.kind,
                    EventKind::CopyScriptFinished {
                        script: CopyScript::Teardown,
                        ..
                    }
                )
        })
    });
}

async fn close(stage: &TaskStage, client: &mut OperatorClient, task: &TaskAddress) {
    wait_until("the question about the silent turn", || {
        stage.events_of(&task.project).iter().any(|event| {
            event.occurrence.task == Some(task.task)
                && matches!(event.occurrence.kind, EventKind::AttentionRaised { .. })
        })
    });
    soon(client.signal_ready(task)).await.unwrap();
    wait_for_the_teardown_of(stage, task);
}

async fn closed_task(stage: &TaskStage, client: &mut OperatorClient) -> TaskAddress {
    let task = created_task(client, "feature").await;
    close(stage, client, &task).await;
    task
}

async fn add_remark(client: &mut OperatorClient, task: &TaskAddress) {
    soon(client.add_remark(ReviewRemark {
        project: task.project.clone(),
        task: task.task,
        text: "Name the cursor".to_owned(),
        file: None,
        line: None,
    }))
    .await
    .unwrap();
}

async fn tasks_with_a_listed_copy(client: &mut OperatorClient, project: &str) -> Vec<u64> {
    soon(client.list_copies(project))
        .await
        .unwrap()
        .into_iter()
        .map(|copy| copy.task)
        .collect()
}

async fn write_the_config_and_let_the_daemon_see_it(
    stage: &TaskStage,
    client: &mut OperatorClient,
    config: &str,
) {
    stage.write_project_config(config);
    soon(client.list_projects()).await.unwrap();
}

async fn wait_until_the_copy_is_listed_again(client: &mut OperatorClient, task: u64) {
    while !tasks_with_a_listed_copy(client, PROJECT)
        .await
        .contains(&task)
    {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn removed_copies(events: &[Event]) -> Vec<RemovedCopy> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CopyRemoved {
                directory,
                after_days,
                checkpoint,
            } => Some(RemovedCopy {
                task: event.occurrence.task?,
                directory: PathBuf::from(directory),
                after_days: *after_days,
                checkpoint: checkpoint.clone(),
            }),
            _ => None,
        })
        .collect()
}

fn reasons_of_kept_copies(events: &[Event]) -> Vec<(Option<u64>, &str)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CopyKept { reason } => Some((event.occurrence.task, reason.as_str())),
            _ => None,
        })
        .collect()
}

fn nothing_was_removed_or_kept(stage: &TaskStage) -> bool {
    let events = stage.events_of_the_task();
    removed_copies(&events).is_empty() && reasons_of_kept_copies(&events).is_empty()
}

fn has_branch(stage: &TaskStage, branch: &str) -> bool {
    !git(&stage.repository(), &["branch", "--list", branch]).is_empty()
}

fn wait_until_a_removal_is_held(stage: &TaskStage) {
    let mark = stage.root().join("removal-is-held");
    wait_until("the hold of the removal", || mark.exists());
}

fn let_removals_go_on(stage: &TaskStage) {
    write(&stage.root().join("removal-may-go-on"), "");
}

fn calls_of_git(stage: &TaskStage) -> usize {
    fs::read_to_string(stage.root().join("calls-of-git"))
        .unwrap()
        .lines()
        .count()
}

fn wait_until_the_daemon_rests(stage: &TaskStage) {
    wait_until("the rest of the daemon", || {
        let calls_before = calls_of_git(stage);
        thread::sleep(PAUSE_THAT_SHOWS_A_RESTING_DAEMON);
        calls_of_git(stage) == calls_before
    });
}

#[tokio::test]
async fn copies_of_tasks_closed_before_the_key_was_written_go_when_their_days_are_over() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    closed_task(&stage, &mut client).await;
    write(&copy_of(&stage, 2).join("draft.txt"), "not committed\n");
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, ONE_DAY).await;

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 23 * HOUR).await;
    let copies_before_the_date = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_before_the_date = nothing_was_removed_or_kept(&stage);
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    let events = stage.events_with(2, "copy_removed");
    let copies_after_the_date = tasks_with_a_listed_copy(&mut client, PROJECT).await;

    assert_eq!(copies_before_the_date, [1, 2]);
    assert!(all_was_quiet_before_the_date);
    assert_eq!(copies_after_the_date, Vec::<u64>::new());
    assert_eq!(
        removed_copies(&events),
        [
            removed_after_a_day(&stage, 1, None),
            removed_after_a_day(&stage, 2, Some(checkpoint_of(2))),
        ]
    );
    for task in [1, 2] {
        assert!(!copy_of(&stage, task).exists());
        assert!(has_branch(&stage, &branch_of(task)));
    }
    assert_eq!(
        git(
            &stage.repository(),
            &["show", &format!("{}:draft.txt", checkpoint_of(2))]
        ),
        "not committed"
    );
}

#[tokio::test]
async fn copy_goes_at_its_date_without_a_restart_and_without_a_command() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, ONE_DAY).await;
    let seconds_since_the_closing = Timestamp::now()
        .duration_since(moment_of(&stage, "task_closed"))
        .as_secs();

    let _client = client_after_seconds_without_the_daemon(
        &mut stage,
        DAY - seconds_since_the_closing - SECONDS_LEFT_AT_THE_START,
    )
    .await;
    stage.events_with(1, "copy_removed");

    let date = moment_of(&stage, "task_closed") + SignedDuration::from_secs(DAY);
    assert!(
        moment_of(&stage, "daemon_started") < date,
        "arteld started after the date"
    );
    assert!(moment_of(&stage, "copy_removed") >= date);
}

fn moment_of(stage: &TaskStage, kind_name: &str) -> Timestamp {
    events_named(&stage.events(), kind_name)
        .last()
        .unwrap()
        .occurrence
        .time
}

#[tokio::test]
async fn term_waits_for_open_tasks_and_for_the_one_that_is_to_replace_the_copy() {
    let mut stage = stage();
    stage.write_project_config(ONE_DAY);
    let mut client = client_with_the_project(&stage).await;
    let replaced = closed_task(&stage, &mut client).await;
    add_remark(&mut client, &replaced).await;
    let directory_of_the_replaced = copy_of(&stage, 1).display().to_string();
    git(
        &stage.repository(),
        &["worktree", "lock", &directory_of_the_replaced],
    );
    soon(client.reopen_task(&replaced, None, false))
        .await
        .unwrap();
    stage.events_with_attention(1, "copy_setup_failed");
    created_task(&mut client, "feature").await;
    stage.events_with_attention(2, "no_ready_signal");
    git(
        &stage.repository(),
        &["worktree", "unlock", &directory_of_the_replaced],
    );

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 3 * DAY).await;
    let copies_of_open_tasks = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_for_open_tasks = nothing_was_removed_or_kept(&stage);
    let replacing = TaskAddress {
        project: PROJECT.to_owned(),
        task: 2,
    };
    soon(client.abandon_task(&replacing)).await.unwrap();
    wait_for_the_teardown_of(&stage, &replacing);
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 23 * HOUR).await;
    let copies_a_day_after_the_closing = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    stage.stage.write_program("git", GIT_THAT_HOLDS_REMOVALS);
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    wait_until_a_removal_is_held(&stage);
    let refusal_to_go_on = refusal_of(soon(client.reopen_task(&replacing, None, false)).await);
    let_removals_go_on(&stage);
    let events = stage.events_with(1, "copy_removed");

    assert_eq!(copies_of_open_tasks, [1, 3]);
    assert!(all_was_quiet_for_open_tasks);
    assert_eq!(copies_a_day_after_the_closing, [1, 3]);
    assert_eq!(refusal_to_go_on, busy_with_the_removal_of(1));
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
    assert!(copy_of(&stage, 3).exists());
}

fn busy_with_the_removal_of(task: u64) -> String {
    format!(
        "task {PROJECT}/{task} is busy: the term of its working copy is over \
         and the copy is being removed, try again after that"
    )
}

#[tokio::test]
async fn copies_go_one_by_one_and_the_daemon_answers_meanwhile() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    stage.write_project_config(ONE_DAY);
    let mut client = client_with_the_project(&stage).await;
    let first = closed_task(&stage, &mut client).await;
    add_remark(&mut client, &first).await;
    closed_task(&stage, &mut client).await;
    stage.stage.write_program("git", GIT_THAT_HOLDS_REMOVALS);

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    wait_until_a_removal_is_held(&stage);
    let refusal_to_remove = refusal_of(soon(client.remove_copy(&first, true)).await);
    let refusal_to_reopen = refusal_of(soon(client.reopen_task(&first, None, false)).await);
    let copies_during_the_removal = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_during_the_removal = nothing_was_removed_or_kept(&stage);
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, THIRTY_DAYS).await;
    let refusal_after_a_change_of_the_settings =
        refusal_of(soon(client.remove_copy(&first, true)).await);
    let_removals_go_on(&stage);
    let events = stage.events_with(1, "copy_removed");
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    let copies_kept_by_the_longer_term = tasks_with_a_listed_copy(&mut client, PROJECT).await;

    for refusal in [
        refusal_to_remove,
        refusal_to_reopen,
        refusal_after_a_change_of_the_settings,
    ] {
        assert_eq!(refusal, busy_with_the_removal_of(1));
    }
    assert_eq!(copies_during_the_removal, [2]);
    assert!(all_was_quiet_during_the_removal);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
    assert_eq!(copies_kept_by_the_longer_term, [2]);
}

async fn removal_recorded_after_a_kill_and_a_start_with(config: &str) -> Vec<RemovedCopy> {
    let mut stage = stage();
    stage.write_project_config(ONE_DAY);
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    write(&copy_of(&stage, 1).join("draft.txt"), "not committed\n");
    stage
        .stage
        .write_program("git", GIT_THAT_IS_SLOW_TO_REPORT_REMOVALS);
    let _client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    wait_until_a_removal_is_held(&stage);

    stage.kill_daemon();
    let copy_was_gone_at_the_stop = !copy_of(&stage, 1).exists();
    let all_was_quiet_at_the_stop = nothing_was_removed_or_kept(&stage);
    let_removals_go_on(&stage);
    stage.write_project_config(config);
    stage.start_daemon_again();
    let events = stage.events_with(1, "copy_removed");

    assert!(copy_was_gone_at_the_stop);
    assert!(all_was_quiet_at_the_stop);
    removed_copies(&events)
        .into_iter()
        .map(|removed| {
            assert_eq!(removed.directory, copy_of(&stage, 1));
            RemovedCopy {
                directory: PathBuf::new(),
                ..removed
            }
        })
        .collect()
}

#[tokio::test]
async fn removal_cut_by_a_stop_of_the_daemon_is_recorded_at_the_next_start() {
    assert_eq!(
        removal_recorded_after_a_kill_and_a_start_with(ONE_DAY).await,
        [RemovedCopy {
            task: 1,
            directory: PathBuf::new(),
            after_days: Some(1),
            checkpoint: Some(checkpoint_of(1)),
        }]
    );
}

#[tokio::test]
async fn removal_cut_by_a_stop_is_recorded_even_when_the_key_is_gone_by_the_next_start() {
    let _place = Place::on_its_own();
    assert_eq!(
        removal_recorded_after_a_kill_and_a_start_with(NO_TERM).await,
        [RemovedCopy {
            task: 1,
            directory: PathBuf::new(),
            after_days: None,
            checkpoint: Some(checkpoint_of(1)),
        }]
    );
}

#[tokio::test]
async fn copy_that_cannot_go_names_its_reason_once_until_the_reason_changes() {
    let mut stage = stage();
    stage.write_project_config(ONE_DAY);
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    let copy = copy_of(&stage, 1);
    let directory = copy.display().to_string();
    git(
        &stage.repository(),
        &["worktree", "lock", "--reason", "still needed", &directory],
    );
    stage.stage.write_program("git", GIT_THAT_COUNTS_ITS_CALLS);

    let _client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    stage.events_with(1, "copy_kept");
    wait_until_the_daemon_rests(&stage);
    let mut client = client_after_seconds_without_the_daemon(&mut stage, HOUR).await;
    wait_until_the_copy_is_listed_again(&mut client, 1).await;
    let events_after_another_look = stage.events_of_the_task();
    git(&stage.repository(), &["worktree", "unlock", &directory]);
    git(&copy, &["checkout", "--quiet", "--detach"]);
    let _client = client_after_seconds_without_the_daemon(&mut stage, HOUR).await;
    let events_with_another_reason = stage.events_with(2, "copy_kept");
    git(&copy, &["checkout", "--quiet", &branch_of(1)]);
    let _client = client_after_seconds_without_the_daemon(&mut stage, HOUR).await;
    let events = stage.events_with(1, "copy_removed");

    let locked = (
        Some(1),
        "the working copy is locked with `git worktree lock`: still needed",
    );
    let on_no_branch = (
        Some(1),
        "the working copy stands on no branch, its own is task/1-add-the-cursor",
    );
    assert_eq!(reasons_of_kept_copies(&events_after_another_look), [locked]);
    assert_eq!(
        reasons_of_kept_copies(&events_with_another_reason),
        [locked, on_no_branch]
    );
    assert_eq!(reasons_of_kept_copies(&events), [locked, on_no_branch]);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
}

#[tokio::test]
async fn copy_whose_teardown_failed_stays_until_the_human_deletes_it() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    stage.write_project_config("[worktree]\nteardown = [\"exit 3\"]\n");
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    stage.write_project_config("[worktree]\ntimeout = \"300ms\"\nteardown = [\"sleep 60\"]\n");
    closed_task(&stage, &mut client).await;
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, ONE_DAY).await;

    let _client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    let events_with_both_reasons = stage.events_with(2, "copy_kept");
    let both_copies_stayed = copy_of(&stage, 1).exists() && copy_of(&stage, 2).exists();
    fs::remove_dir_all(copy_of(&stage, 1)).unwrap();
    let _client = client_after_seconds_without_the_daemon(&mut stage, HOUR).await;
    let events = stage.events_with(1, "copy_removed");

    assert_eq!(
        reasons_of_kept_copies(&events_with_both_reasons),
        [
            (
                Some(1),
                "the teardown of the working copy ended with exit code 3"
            ),
            (
                Some(2),
                "the teardown of the working copy ran longer than its time limit"
            ),
        ]
    );
    assert!(both_copies_stayed);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
    assert!(copy_of(&stage, 2).exists());
}

#[tokio::test]
async fn broken_config_keeps_the_copies_of_its_own_project_only() {
    let _place = Place::of_a_test_that_leaves_no_process();
    const OTHER_PROJECT: &str = "api";
    let config_of_the_other_project = format!("projects/{OTHER_PROJECT}/config.toml");
    let mut stage = stage();
    stage.write_project_config(ONE_DAY);
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    let other_repository = stage.stage.repository("api-repository");
    soon(client.add_project(OTHER_PROJECT, &other_repository))
        .await
        .unwrap();
    let created = soon(client.create_task(OTHER_PROJECT, "feature", TASK_TITLE, None))
        .await
        .unwrap();
    let other_task = TaskAddress {
        project: created.project,
        task: created.task,
    };
    close(&stage, &mut client, &other_task).await;
    stage
        .stage
        .write_into_data_directory(&config_of_the_other_project, "[worktree]\nkeep_days = 0\n");
    soon(client.list_projects()).await.unwrap();

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * DAY).await;
    stage.events_with(1, "copy_removed");
    let other_copy_stayed = directory_of_the_copy(&stage, OTHER_PROJECT, 1).exists();
    let events_of_the_other_project = stage.events_of(OTHER_PROJECT);
    stage
        .stage
        .write_into_data_directory(&config_of_the_other_project, ONE_DAY);
    soon(client.list_projects()).await.unwrap();
    let _client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    wait_until("the removal of the copy of the repaired project", || {
        !removed_copies(&stage.events_of(OTHER_PROJECT)).is_empty()
    });

    assert!(!copy_of(&stage, 1).exists());
    assert!(other_copy_stayed);
    assert_eq!(removed_copies(&events_of_the_other_project), []);
    assert_eq!(reasons_of_kept_copies(&events_of_the_other_project), []);
    assert!(!directory_of_the_copy(&stage, OTHER_PROJECT, 1).exists());
}

#[tokio::test]
async fn key_written_into_a_running_daemon_leaves_an_hour_that_a_restart_does_not_prolong() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 3 * DAY).await;
    let copies_without_a_key = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, ONE_DAY).await;
    let copies_right_after_the_edit = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 30 * MINUTE).await;
    let copies_within_the_hour = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_within_the_hour = nothing_was_removed_or_kept(&stage);
    let _client = client_after_seconds_without_the_daemon(&mut stage, 31 * MINUTE).await;
    let events = stage.events_with(1, "copy_removed");

    assert_eq!(copies_without_a_key, [1]);
    assert_eq!(copies_right_after_the_edit, [1]);
    assert_eq!(copies_within_the_hour, [1]);
    assert!(all_was_quiet_within_the_hour);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
}

#[tokio::test]
async fn key_written_while_the_daemon_is_stopped_counts_its_hour_from_the_start() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;

    stage.stop_daemon();
    stage.write_project_config(ONE_DAY);
    let mut client = client_of_the_stopped_daemon_started_after(3 * DAY, &mut stage).await;
    let copies_after_the_start = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_after_the_start = nothing_was_removed_or_kept(&stage);
    let _client = client_after_seconds_without_the_daemon(&mut stage, 61 * MINUTE).await;
    let events = stage.events_with(1, "copy_removed");

    assert_eq!(copies_after_the_start, [1]);
    assert!(all_was_quiet_after_the_start);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
}

#[tokio::test]
async fn key_written_while_the_daemon_looks_at_the_settings_leaves_its_hour_too() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;
    stage.stop_daemon();
    stage
        .stage
        .write_program("git", GIT_DURING_WHOSE_ANSWER_THE_KEY_IS_WRITTEN);

    let mut client = client_of_the_stopped_daemon_started_after(3 * DAY, &mut stage).await;
    let key_was_written_at_the_start = fs::read_to_string(
        stage
            .stage
            .data_directory()
            .join("projects/web/config.toml"),
    );
    let copies_after_the_start = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let all_was_quiet_after_the_start = nothing_was_removed_or_kept(&stage);
    let _client = client_after_seconds_without_the_daemon(&mut stage, 61 * MINUTE).await;
    let events = stage.events_with(1, "copy_removed");

    assert_eq!(key_was_written_at_the_start.unwrap(), ONE_DAY);
    assert_eq!(copies_after_the_start, [1]);
    assert!(all_was_quiet_after_the_start);
    assert_eq!(
        removed_copies(&events),
        [removed_after_a_day(&stage, 1, None)]
    );
}

#[tokio::test]
async fn term_made_longer_within_the_hour_saves_the_copy() {
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    closed_task(&stage, &mut client).await;

    let mut client = client_after_seconds_without_the_daemon(&mut stage, 3 * DAY).await;
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, ONE_DAY).await;
    write_the_config_and_let_the_daemon_see_it(&stage, &mut client, THIRTY_DAYS).await;
    let mut client = client_after_seconds_without_the_daemon(&mut stage, 2 * HOUR).await;
    let copies = tasks_with_a_listed_copy(&mut client, PROJECT).await;
    let shown = soon(client.show_task(&TaskAddress {
        project: PROJECT.to_owned(),
        task: 1,
    }))
    .await
    .unwrap();

    assert_eq!(copies, [1]);
    assert!(nothing_was_removed_or_kept(&stage));
    assert_eq!(shown.outcome, Some(TaskOutcome::Done));
    assert!(shown.copy.is_some());
}
