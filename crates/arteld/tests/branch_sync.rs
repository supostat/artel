mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use artel_proto::{
    AttentionReason, BranchLag, ChosenAnswer, Event, EventKind, FinishedSync, OperatorClient,
    SyncMethod, TaskAddress, TaskOutcome,
};
use daemon_stage::{git, write};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, events_named, name_of, names_of, process_is_alive, wait_until,
};
use tokio::time::sleep;

const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(20);
const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";
const REFERENCE_OF_THE_BRANCH: &str = "refs/heads/task/1-add-the-cursor";

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const APPROVED_STEP_THEN_ANOTHER_ONE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true

[[step]]
id = "polish"
instruction = "Polish the feature."
"#;

const SIGNING_PROGRAM_THAT_HOLDS_A_REBASE: &str = r#"#!/bin/sh
cat > /dev/null
stage=$(dirname "$0")
if test -d "$(git rev-parse --git-path rebase-merge)" && ! test -f "$stage/sync-may-pass"; then
  touch "$stage/sync-is-held"
  sleep 600
fi
echo '[GNUPG:] SIG_CREATED ' >&2
echo '-----BEGIN PGP SIGNATURE-----'
echo 'signed by the demo program'
echo '-----END PGP SIGNATURE-----'
"#;

const EVENTS_AROUND_A_SYNC: [&str; 8] = [
    "turn_started",
    "branch_checked",
    "branch_sync_started",
    "branch_sync_cancelled",
    "branch_sync_finished",
    "gate_finished",
    "attention_raised",
    "task_closed",
];

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn stage_where_main_gets(file: &str, scenario: &str, steps: &str, sync: &str) -> TaskStage {
    let stage = stage_with(scenario, steps);
    let commit_to_main = stage.shell_command_committing_into_repository(file, "from main");
    stage.write_project_config(&format!(
        "{sync}\n[worktree]\nsetup = [{commit_to_main:?}]\n"
    ));
    stage
}

fn stage_with_a_held_sync(settings_of_the_copy: &str) -> TaskStage {
    let stage = stage_with("work-committed-at-once", STEP_WITH_A_GATE);
    let commit_to_main = stage.shell_command_committing_into_repository("main.txt", "from main");
    stage.write_project_config(&format!(
        "[worktree]\nsetup = [{commit_to_main:?}]\n{settings_of_the_copy}"
    ));
    let signing_program = stage.root().join("signing-program");
    write(&signing_program, SIGNING_PROGRAM_THAT_HOLDS_A_REBASE);
    fs::set_permissions(&signing_program, fs::Permissions::from_mode(0o755)).unwrap();
    for (setting, value) in [
        ("commit.gpgSign", "true"),
        ("gpg.program", signing_program.to_str().unwrap()),
    ] {
        git(&stage.repository(), &["config", setting, value]);
    }
    stage
}

fn wait_until_the_sync_is_held(stage: &TaskStage) -> u32 {
    let sync_is_held = stage.root().join("sync-is-held");
    wait_until("the hold of the sync", || sync_is_held.exists());
    let events = stage.events_with(1, "branch_sync_started");
    let EventKind::BranchSyncStarted { pid, .. } = events_named(&events, "branch_sync_started")[0]
        .occurrence
        .kind
    else {
        panic!("{events:#?}");
    };
    pid
}

fn let_the_sync_pass(stage: &TaskStage) {
    fs::write(stage.root().join("sync-may-pass"), "").unwrap();
}

fn order_around_the_syncs(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(name_of)
        .filter(|name| EVENTS_AROUND_A_SYNC.contains(&name.as_str()))
        .collect()
}

fn lags_found_by_the_checks(events: &[Event]) -> Vec<Option<BranchLag>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::BranchChecked(checked_branch) => Some(checked_branch.lag.clone()),
            _ => None,
        })
        .collect()
}

fn finished_syncs(events: &[Event]) -> Vec<FinishedSync> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::BranchSyncFinished(finished_sync) => Some(finished_sync.clone()),
            _ => None,
        })
        .collect()
}

fn outcome_of_the_task(events: &[Event]) -> Option<TaskOutcome> {
    events.iter().find_map(|event| match event.occurrence.kind {
        EventKind::TaskClosed { outcome, .. } => Some(outcome),
        _ => None,
    })
}

fn one_commit_behind(stage: &TaskStage) -> Option<BranchLag> {
    Some(BranchLag {
        main_commit: git(&stage.repository(), &["rev-parse", "main"]),
        commits_behind: 1,
    })
}

fn subjects_above_main(stage: &TaskStage) -> String {
    git(
        &stage.repository(),
        &["log", "--format=%s", &format!("main..{BRANCH_OF_THE_TASK}")],
    )
}

fn commits_of_main_missing_on_the_branch(stage: &TaskStage) -> String {
    git(
        &stage.repository(),
        &["rev-list", &format!("{BRANCH_OF_THE_TASK}..main")],
    )
}

fn standing_of(copy: &Path) -> String {
    [
        ["symbolic-ref", "HEAD"],
        ["log", "--format=%s"],
        ["status", "--porcelain"],
    ]
    .map(|arguments| git(copy, &arguments))
    .join("\n")
}

async fn reason_of_the_task_to_stand_still(
    client: &mut OperatorClient,
    task: &TaskAddress,
) -> String {
    let stalled = async {
        loop {
            if let Some(reason) = client.show_task(task).await.unwrap().stalled {
                return reason;
            }
            sleep(PAUSE_BETWEEN_LOOKS).await;
        }
    };
    soon(stalled).await
}

fn standing_before_the_sync() -> String {
    format!("{REFERENCE_OF_THE_BRANCH}\nAdd the cursor\nStart the project\n")
}

#[tokio::test]
async fn branch_that_fell_behind_takes_main_in_without_a_turn_of_the_agent() {
    for (setting, method, subjects) in [
        ("", SyncMethod::Rebase, "Add the cursor"),
        (
            "sync = \"merge\"",
            SyncMethod::Merge,
            "Merge commit\nAdd the cursor",
        ),
    ] {
        let stage = stage_where_main_gets(
            "main.txt",
            "work-committed-at-once",
            STEP_WITH_A_GATE,
            setting,
        );
        let mut client = client_with_the_project(&stage).await;

        let task = created_task(&mut client, "feature").await;
        let events = stage.events_with(1, "task_closed");
        let shown = soon(client.show_task(&task)).await.unwrap();

        assert_eq!(
            order_around_the_syncs(&events),
            [
                "turn_started",
                "branch_checked",
                "branch_sync_started",
                "branch_sync_finished",
                "branch_checked",
                "gate_finished",
                "task_closed",
            ]
        );
        assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
        assert_eq!(
            lags_found_by_the_checks(&events),
            [one_commit_behind(&stage), None]
        );
        let EventKind::BranchSyncStarted {
            method: started_method,
            main_commit,
            ..
        } = &events_named(&events, "branch_sync_started")[0]
            .occurrence
            .kind
        else {
            panic!("{events:#?}");
        };
        assert_eq!(*started_method, method);
        assert_eq!(
            Some(main_commit),
            one_commit_behind(&stage)
                .as_ref()
                .map(|lag| &lag.main_commit)
        );
        assert_eq!(
            finished_syncs(&events),
            [FinishedSync::Synchronized {
                commit: git(&stage.repository(), &["rev-parse", BRANCH_OF_THE_TASK]),
            }]
        );
        assert_eq!(commits_of_main_missing_on_the_branch(&stage), "");
        let subjects_above_main = subjects_above_main(&stage);
        for (subject, expected) in subjects_above_main.lines().zip(subjects.lines()) {
            assert!(subject.starts_with(expected), "{subjects_above_main}");
        }
        let last_check = shown.branch.unwrap().last_check.unwrap();
        assert_eq!(last_check.lag, None);
        assert_eq!(last_check.commits.len(), subjects.lines().count());
        assert_eq!(
            shown.copy.unwrap().base_branch.as_deref(),
            Some("refs/heads/main")
        );
    }
}

#[tokio::test]
async fn conflict_goes_to_the_agent_and_the_gate_runs_again_without_a_lost_attempt() {
    let stage = stage_with("conflict-with-main", "");
    let main_has_moved = stage.root().join("main-has-moved");
    let first_run_moves_main_and_fails = format!(
        "test -f '{marker}' || {{ touch '{marker}'; {commit}; false; }}",
        marker = main_has_moved.display(),
        commit = stage.shell_command_committing_into_repository("feature.txt", "feed"),
    );
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Implement the feature.\"\n\
             gate = [{first_run_moves_main_and_fails:?}, \"grep -q 'cursor of the feed' feature.txt\"]\n\
             base_gate = false\nmax_attempts = 2\n"
        ),
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        order_around_the_syncs(&events),
        [
            "turn_started",
            "branch_checked",
            "gate_finished",
            "turn_started",
            "branch_checked",
            "branch_sync_started",
            "branch_sync_finished",
            "turn_started",
            "branch_checked",
            "gate_finished",
            "task_closed",
        ]
    );
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        finished_syncs(&events),
        [FinishedSync::Undone {
            conflicting_files: vec!["feature.txt".to_owned()],
            timed_out: false,
        }]
    );
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 3);
    let main_commit = git(&stage.repository(), &["rev-parse", "main"]);
    assert!(
        prompt.contains(&format!("Run `git rebase {main_commit}` yourself")),
        "{prompt}"
    );
    assert!(prompt.contains("CONFLICT (add/add)"), "{prompt}");
    assert_eq!(
        subjects_above_main(&stage),
        "Test the cursor\nAdd the cursor"
    );
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), "");
}

#[tokio::test]
async fn conflict_that_is_never_resolved_waits_for_the_human_who_can_accept_it() {
    let stage = stage_where_main_gets(
        "feature.txt",
        "conflict-never-resolved",
        STEP_WITH_A_GATE,
        "",
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "branch_not_ready");
    let attention_item = only_attention_item(&mut client).await;
    let standing_of_the_copy = standing_of(&stage.copy_directory());

    soon(client.answer_attention(
        &task,
        attention_item.number,
        ChosenAnswer::Option("accept".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(attention_item.reason, AttentionReason::BranchNotReady);
    assert!(
        attention_item
            .question
            .contains("Files in conflict: feature.txt."),
        "{attention_item:#?}"
    );
    assert!(
        attention_item
            .output
            .as_deref()
            .is_some_and(|output| output.contains("CONFLICT (add/add)")),
        "{attention_item:#?}"
    );
    assert_eq!(standing_of_the_copy, standing_before_the_sync());
    assert_eq!(finished_syncs(&events).len(), 3);
    assert_eq!(events_named(&events, "gate_finished").len(), 1);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        shown.branch.unwrap().last_check.unwrap().lag,
        one_commit_behind(&stage)
    );
}

#[tokio::test]
async fn sync_cut_short_by_the_restart_is_undone_and_starts_over_from_the_check() {
    let mut stage = stage_with_a_held_sync("");
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let git_of_the_first_sync = wait_until_the_sync_is_held(&stage);

    stage.kill_daemon();
    let git_outlived_its_daemon = process_is_alive(git_of_the_first_sync);
    let_the_sync_pass(&stage);
    stage.start_daemon_again();
    let events = stage.events_with(1, "task_closed");

    assert!(git_outlived_its_daemon);
    assert!(!process_is_alive(git_of_the_first_sync));
    let names_since_the_restart = names_of(&stage.events_since_the_last_start_of_the_daemon());
    assert_eq!(
        names_since_the_restart[..7],
        [
            "daemon_started",
            "branch_sync_finished",
            "branch_checked",
            "branch_sync_started",
            "branch_sync_finished",
            "branch_checked",
            "gate_started",
        ]
    );
    assert_eq!(
        finished_syncs(&events),
        [
            FinishedSync::Stopped,
            FinishedSync::Synchronized {
                commit: git(&stage.repository(), &["rev-parse", BRANCH_OF_THE_TASK]),
            },
        ]
    );
    assert_eq!(events_named(&events, "turn_started").len(), 1);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(subjects_above_main(&stage), "Add the cursor");
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), "");
}

#[tokio::test]
async fn stopped_sync_is_undone_and_the_step_waits_for_a_new_signal() {
    let stage = stage_with_a_held_sync("");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let git_of_the_first_sync = wait_until_the_sync_is_held(&stage);

    soon(client.stop_task(&task)).await.unwrap();
    let events_of_the_stop = stage.events_with(1, "branch_sync_finished");
    let standing_after_the_stop = standing_of(&stage.copy_directory());
    let_the_sync_pass(&stage);
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert!(!process_is_alive(git_of_the_first_sync));
    assert_eq!(
        order_around_the_syncs(&events_of_the_stop),
        [
            "turn_started",
            "branch_checked",
            "branch_sync_started",
            "branch_sync_cancelled",
            "branch_sync_finished",
        ]
    );
    assert_eq!(finished_syncs(&events_of_the_stop), [FinishedSync::Stopped]);
    assert_eq!(standing_after_the_stop, standing_before_the_sync());
    assert_eq!(events_named(&events, "turn_started").len(), 1);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), "");
}

#[tokio::test]
async fn skipped_step_gives_its_copy_to_the_next_one_only_after_the_sync_is_undone() {
    let stage = stage_with_a_held_sync("");
    stage.write_workflow("feature", APPROVED_STEP_THEN_ANOTHER_ONE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let git_of_the_sync = wait_until_the_sync_is_held(&stage);

    soon(client.skip_step(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_ended");

    assert!(!process_is_alive(git_of_the_sync));
    let names = names_of(&events);
    let request = names
        .iter()
        .position(|name| name == "step_leave_requested")
        .unwrap();
    assert_eq!(
        names[request..request + 7],
        [
            "step_leave_requested",
            "branch_sync_cancelled",
            "step_skipped",
            "step_entered",
            "branch_sync_finished",
            "checkpoint_saved",
            "turn_started",
        ]
    );
    assert_eq!(finished_syncs(&events), [FinishedSync::Stopped]);
    assert_eq!(
        standing_of(&stage.copy_directory()),
        standing_before_the_sync()
    );
}

#[tokio::test]
async fn abandoned_task_gives_its_copy_to_the_teardown_only_after_the_sync_is_undone() {
    let stage = stage_with_a_held_sync(
        "teardown = [\"git symbolic-ref HEAD && git log --format=%s && git status --porcelain\"]\n",
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    wait_until_the_sync_is_held(&stage);

    soon(client.abandon_task(&task)).await.unwrap();
    let events = stage.events_with(2, "copy_script_finished");

    let names = names_of(&events);
    let tail_of_the_names = &names[names.len() - 3..];
    assert_eq!(
        tail_of_the_names,
        [
            "task_closed",
            "branch_sync_finished",
            "copy_script_finished"
        ]
    );
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Abandoned));
    assert_eq!(finished_syncs(&events), [FinishedSync::Stopped]);
    let output_of_the_teardown = stage.body_text(events.last().unwrap());
    assert!(
        output_of_the_teardown.ends_with(&format!("\n{}", standing_before_the_sync())),
        "{output_of_the_teardown}"
    );
}

#[tokio::test]
async fn sync_over_the_limit_of_the_copy_is_undone_and_told_to_the_agent() {
    let stage = stage_with_a_held_sync("timeout = \"5s\"\n");
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(2, "turn_ended");

    assert_eq!(
        finished_syncs(&events),
        [FinishedSync::Undone {
            conflicting_files: Vec::new(),
            timed_out: true,
        }]
    );
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(
        prompt.contains("was stopped because it ran longer than its time limit"),
        "{prompt}"
    );
    assert_eq!(
        standing_of(&stage.copy_directory()),
        standing_before_the_sync()
    );
}

#[tokio::test]
async fn approved_step_shows_the_synchronized_branch_and_the_next_session_reads_only_its_changes() {
    let mut stage = stage_where_main_gets(
        "main.txt",
        "work-committed-at-once",
        APPROVED_STEP_THEN_ANOTHER_ONE,
        "",
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events_before_the_approval = stage.events_with_attention(1, "approval");
    let missing_commits_at_the_approval = commits_of_main_missing_on_the_branch(&stage);

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    soon(client.approve_step(&task)).await.unwrap();
    stage.events_with(2, "turn_ended");

    assert_eq!(
        order_around_the_syncs(&events_before_the_approval),
        [
            "turn_started",
            "branch_checked",
            "branch_sync_started",
            "branch_sync_finished",
            "branch_checked",
            "attention_raised",
        ]
    );
    assert_eq!(missing_commits_at_the_approval, "");
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(
        prompt.contains("Changes of the working copy since the task started:"),
        "{prompt}"
    );
    assert!(prompt.contains("feature.txt"), "{prompt}");
    assert!(!prompt.contains("main.txt"), "{prompt}");
}

#[tokio::test]
async fn task_stands_still_while_its_main_branch_is_gone() {
    let mut stage = stage_with("conflict-with-main", "");
    let first_run_takes_main_away_and_fails = format!(
        "test -f '{marker}' || {{ touch '{marker}'; git -C '{repository}' branch --move main trunk; false; }}",
        marker = stage.root().join("main-is-gone").display(),
        repository = stage.repository().display(),
    );
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Implement the feature.\"\n\
             gate = [{first_run_takes_main_away_and_fails:?}]\nbase_gate = false\n"
        ),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;

    let reason_to_stand_still = reason_of_the_task_to_stand_still(&mut client, &task).await;
    let gates_before_the_return = events_named(&stage.events(), "gate_started").len();
    git(&stage.repository(), &["branch", "--move", "trunk", "main"]);
    stage.kill_daemon();
    stage.start_daemon_again();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        reason_to_stand_still,
        "the branch of task web/1 could not be checked: \
         main branch refs/heads/main does not exist"
    );
    assert_eq!(gates_before_the_return, 1);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
}
