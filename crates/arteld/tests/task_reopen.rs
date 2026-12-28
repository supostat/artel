mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};

use artel_proto::{
    CheckedBranch, ChosenAnswer, ContinuedTask, Event, EventKind, ListedAttention, ListedTask,
    OperatorClient, ReviewRemark, SavedWork, TaskAddress, TaskOutcome, UncommittedWork,
    WrittenRemark,
};
use daemon_stage::raw_connection::{REFUSED, RawConnection};
use daemon_stage::{git, write};
use serde_json::json;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, created_task_on,
    only_attention_item, refusal_of, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TASK_TITLE, TaskStage, events_named, wait_until};

const BRANCH: &str = "task/1-add-the-cursor";

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const IMPLEMENT_THEN_REVIEW: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
"#;

const FIX_THEN_REVIEW: &str = r#"
[[step]]
id = "fix"
instruction = "Fix the feature."

[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
"#;

fn stage_with_one_agent() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "remarks-worked-off");
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn address_of(task: &ListedTask) -> TaskAddress {
    TaskAddress {
        project: task.project.clone(),
        task: task.task,
    }
}

fn directory_of_the_copy_of(stage: &TaskStage, task: u64) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("worktrees")
        .join(format!("{PROJECT}-{task}"))
}

fn file_that_ends_the_script(stage: &TaskStage) -> PathBuf {
    stage.root().join("script-may-end")
}

fn let_the_script_wait_for_a_file(stage: &TaskStage, script: &str) {
    let commands = format!(
        "until [ -e '{}' ]; do sleep 0.02; done",
        file_that_ends_the_script(stage).display()
    );
    stage.write_project_config(&format!("[worktree]\n{script} = [{commands:?}]\n"));
}

async fn add_remark(client: &mut OperatorClient, task: &TaskAddress, text: &str) -> ListedTask {
    soon(client.add_remark(remark_to(task, text, None, None)))
        .await
        .unwrap()
}

fn remark_to(
    task: &TaskAddress,
    text: &str,
    file: Option<&str>,
    line: Option<u32>,
) -> ReviewRemark {
    ReviewRemark {
        project: task.project.clone(),
        task: task.task,
        text: text.to_owned(),
        file: file.map(str::to_owned),
        line,
    }
}

fn written_remark(text: &str, file: Option<&str>, line: Option<u32>) -> WrittenRemark {
    WrittenRemark {
        text: text.to_owned(),
        file: file.map(str::to_owned),
        line,
    }
}

async fn done_task(stage: &TaskStage, client: &mut OperatorClient) -> TaskAddress {
    let task = created_task(client, "feature").await;
    stage.events_with(2, "copy_script_finished");
    task
}

async fn done_task_with_a_remark(stage: &TaskStage, client: &mut OperatorClient) -> TaskAddress {
    let task = done_task(stage, client).await;
    add_remark(client, &task, "Name the cursor").await;
    task
}

fn refusal_to_reopen(stage: &TaskStage, task: &TaskAddress, workflow: Option<&str>) -> String {
    let mut params = json!({"project": task.project, "task": task.task});
    if let Some(workflow) = workflow {
        params["workflow"] = json!(workflow);
    }
    let answer = RawConnection::greeted(&stage.stage).answer_to(json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "task.reopen",
        "params": params,
    }));
    assert_eq!(answer["error"]["code"], REFUSED, "answer: {answer}");
    answer["error"]["message"].as_str().unwrap().to_owned()
}

fn events_of(events: &[Event], task: u64) -> Vec<Event> {
    events
        .iter()
        .filter(|event| event.occurrence.task == Some(task))
        .cloned()
        .collect()
}

fn remarks_given_to(events: &[Event], task: u64) -> Vec<WrittenRemark> {
    events_of(events, task)
        .into_iter()
        .find_map(|event| match event.occurrence.kind {
            EventKind::TaskCreated { remarks, .. } => Some(remarks),
            _ => None,
        })
        .expect("the task was created")
}

fn outcomes(events: &[Event]) -> Vec<(Option<u64>, TaskOutcome)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::TaskClosed { outcome, .. } => Some((event.occurrence.task, outcome)),
            _ => None,
        })
        .collect()
}

fn removed_copies(events: &[Event]) -> Vec<(Option<u64>, String)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::CopyRemoved { directory, .. } => {
                Some((event.occurrence.task, directory.clone()))
            }
            _ => None,
        })
        .collect()
}

fn last_branch_check(events: &[Event]) -> &CheckedBranch {
    events
        .iter()
        .rev()
        .find_map(|event| match &event.occurrence.kind {
            EventKind::BranchChecked(checked_branch) => Some(checked_branch),
            _ => None,
        })
        .expect("the branch was checked")
}

fn commits_and_marks(checked_branch: &CheckedBranch) -> Vec<(&str, bool)> {
    checked_branch
        .commits
        .iter()
        .map(|commit| (commit.subject.as_str(), commit.earlier))
        .collect()
}

fn assert_starts_with(text: &str, start: &str) {
    assert!(text.starts_with(start), "text: {text}\nstart: {start}");
}

#[tokio::test]
async fn three_tasks_in_a_row_work_on_one_branch_and_every_session_learns_what_came_before() {
    let stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            ("builder", "remarks-worked-off"),
            ("reviewer", "step-done-three-times"),
        ],
        "implement = [\"builder\"]\nreview = [\"reviewer\"]",
    );
    stage.write_workflow("feature", IMPLEMENT_THEN_REVIEW);
    stage.write_workflow("fix", FIX_THEN_REVIEW);
    let repository = stage.repository();
    let main_commit = git(&repository, &["rev-parse", "main"]);
    let mut client = client_with_the_project(&stage).await;

    let first = done_task(&stage, &mut client).await;
    let shown_when_done = soon(client.show_task(&first)).await.unwrap();
    soon(client.add_remark(remark_to(
        &first,
        "Name the cursor",
        Some("feature.txt"),
        Some(1),
    )))
    .await
    .unwrap();
    let remarked = add_remark(&mut client, &first, "Keep it short").await;
    let shown_with_remarks = soon(client.show_task(&first)).await.unwrap();
    let tip_of_the_first = git(&repository, &["rev-parse", BRANCH]);

    let second = soon(client.reopen_task(&first, None, false)).await.unwrap();
    let events_of_two_tasks = stage.events_with(4, "copy_script_finished");
    let first_after_the_reopening = soon(client.show_task(&first)).await.unwrap();
    let second_copy = stage
        .repository()
        .join("../data/projects/web/worktrees/web-2");
    let second_copy_stands_on = git(&second_copy, &["symbolic-ref", "--short", "HEAD"]);

    let second_address = address_of(&second);
    add_remark(&mut client, &second_address, "Mention the cursor").await;
    let third = soon(client.reopen_task(&second_address, Some("fix"), false))
        .await
        .unwrap();
    let events = stage.events_with(6, "copy_script_finished");
    let shown_second = soon(client.show_task(&second_address)).await.unwrap();
    let shown_third = soon(client.show_task(&address_of(&third))).await.unwrap();
    let listed = soon(client.list_tasks(None)).await.unwrap();
    let refusal_of_a_late_remark =
        refusal_of(soon(client.add_remark(remark_to(&first, "Too late", None, None))).await);

    assert_eq!(remarked.outcome, Some(TaskOutcome::Done));
    assert_eq!(
        shown_with_remarks.remarks,
        [
            written_remark("Name the cursor", Some("feature.txt"), Some(1)),
            written_remark("Keep it short", None, None),
        ]
    );
    assert_eq!(
        (second.task, second.title.as_str(), second.continues),
        (2, TASK_TITLE, Some(1))
    );
    let events_of_the_second = events_of(&events_of_two_tasks, 2);
    let EventKind::TaskCreated {
        title,
        workflow,
        branch,
        continues,
        remarks,
        ..
    } = &events_of_the_second[0].occurrence.kind
    else {
        panic!("{:?}", events_of_the_second[0]);
    };
    assert_eq!(
        (title.as_str(), workflow.as_str(), branch.as_deref()),
        (TASK_TITLE, "feature", Some(BRANCH))
    );
    assert_eq!(
        continues,
        &Some(ContinuedTask {
            task: 1,
            copy_of_task: None,
            saved_work: Some(SavedWork {
                checkpoint: format!(
                    "refs/checkpoints/1/before-reopening-{}",
                    events_of_the_second[0].sequence_number
                ),
                uncommitted: UncommittedWork::Absent,
            }),
            accepted_work: None,
        })
    );
    assert_eq!(*remarks, shown_with_remarks.remarks);

    assert_eq!(
        removed_copies(&events),
        [
            (
                Some(1),
                shown_when_done.copy.as_ref().unwrap().directory.clone()
            ),
            (
                Some(2),
                directory_of_the_copy_of(&stage, 2).display().to_string()
            ),
        ]
    );
    assert!(!directory_of_the_copy_of(&stage, 1).exists());
    assert_eq!(second_copy_stands_on, BRANCH);
    let copy_of_the_second = events_named(&events_of_the_second, "copy_created");
    let [
        Event {
            occurrence:
                artel_proto::Occurrence {
                    kind: EventKind::CopyCreated { branch, base, .. },
                    ..
                },
            ..
        },
    ] = copy_of_the_second[..]
    else {
        panic!("one copy is created: {copy_of_the_second:#?}");
    };
    assert_eq!((branch.as_str(), base), (BRANCH, &tip_of_the_first));

    assert_eq!(
        outcomes(&events),
        [
            (Some(1), TaskOutcome::Done),
            (Some(2), TaskOutcome::Done),
            (Some(3), TaskOutcome::Done),
        ]
    );
    assert_eq!(
        commits_and_marks(last_branch_check(&events_of_the_second)),
        [("Draft the cursor", true), ("Name the cursor", false)]
    );
    assert_eq!(
        commits_and_marks(last_branch_check(&events_of(&events, 3))),
        [
            ("Draft the cursor", true),
            ("Name the cursor", true),
            ("Mention the cursor", false),
        ]
    );
    assert_eq!(
        git(
            &repository,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"]
        ),
        format!("main\n{BRANCH}")
    );

    assert_eq!(first_after_the_reopening.outcome, Some(TaskOutcome::Done));
    assert_eq!(first_after_the_reopening.steps, shown_when_done.steps);
    assert_eq!(first_after_the_reopening.copy, None);
    assert_eq!(first_after_the_reopening.remarks, []);
    assert_eq!(first_after_the_reopening.continued_by, Some(2));
    assert_eq!(
        (shown_second.continues, shown_second.continued_by),
        (Some(1), Some(3))
    );
    assert_eq!(
        (shown_third.continues, shown_third.continued_by),
        (Some(2), None)
    );
    assert_eq!(shown_third.workflow, "fix");
    assert_eq!(
        listed.iter().map(|task| task.continues).collect::<Vec<_>>(),
        [None, Some(1), Some(2)]
    );
    assert_eq!(
        refusal_of_a_late_remark,
        "task web/1 is continued by task web/2: go on with that one"
    );
    assert_eq!(
        refusal_to_reopen(&stage, &first, None),
        "task web/1 is continued by task web/2: go on with that one"
    );

    let briefing_of_the_second = format!(
        "The task continues task 1 on branch `{BRANCH}`, which already holds its work. \
         The human left remarks on that work, this task is to deal with them.\n\n\
         Remarks:\n\
         1. feature.txt:1: Name the cursor\n\
         2. Keep it short\n\n\
         Steps passed by the earlier tasks:\n\
         - task 1, `implement`: The cursor is drafted.\n\
         - task 1, `review`: Nothing to add.\n\n"
    );
    let changes_since_main =
        format!("Changes of the working copy since commit `{main_commit}`:\ndiff --git");
    let first_prompt_of_the_second = stage.prompt_of_turn("builder", 2);
    assert_starts_with(
        &first_prompt_of_the_second,
        &format!("{briefing_of_the_second}{changes_since_main}"),
    );
    assert!(
        first_prompt_of_the_second.contains("+draft"),
        "prompt: {first_prompt_of_the_second}"
    );
    assert!(
        first_prompt_of_the_second.ends_with("\n\nTask: Add the cursor\n\nImplement the feature."),
        "prompt: {first_prompt_of_the_second}"
    );
    assert_starts_with(
        &stage.prompt_of_turn("reviewer", 2),
        &format!(
            "You continue a task that another session worked on.\n\n\
             {briefing_of_the_second}\
             Steps passed so far:\n\
             - `implement`: The cursor is named.\n\n\
             {changes_since_main}"
        ),
    );
    assert_starts_with(
        &stage.prompt_of_turn("builder", 3),
        &format!(
            "The task continues task 2 on branch `{BRANCH}`, which already holds its work. \
             The human left remarks on that work, this task is to deal with them.\n\n\
             Remarks:\n\
             1. Mention the cursor\n\n\
             Steps passed by the earlier tasks:\n\
             - task 1, `implement`: The cursor is drafted.\n\
             - task 1, `review`: Nothing to add.\n\
             - task 2, `implement`: The cursor is named.\n\
             - task 2, `review`: Nothing to add.\n\n\
             {changes_since_main}"
        ),
    );
}

#[tokio::test]
async fn remarks_an_abandoned_task_did_not_work_off_go_on_together_with_the_new_ones() {
    let stage = stage_with_one_agent();
    let mut client = client_with_the_project(&stage).await;
    let first = done_task_with_a_remark(&stage, &mut client).await;
    let_the_script_wait_for_a_file(&stage, "setup");

    let second = address_of(&soon(client.reopen_task(&first, None, false)).await.unwrap());
    let shown_while_open = soon(client.show_task(&second)).await.unwrap();
    soon(client.abandon_task(&second)).await.unwrap();
    stage.events_with(4, "copy_script_finished");
    let shown_when_abandoned = soon(client.show_task(&second)).await.unwrap();
    let third = address_of(
        &soon(client.reopen_task(&second, None, false))
            .await
            .unwrap(),
    );
    soon(client.abandon_task(&third)).await.unwrap();
    stage.events_with(6, "copy_script_finished");
    add_remark(&mut client, &third, "Mention the cursor").await;
    let shown_with_a_new_remark = soon(client.show_task(&third)).await.unwrap();
    write(&file_that_ends_the_script(&stage), "");
    soon(client.reopen_task(&third, None, false)).await.unwrap();
    let events = stage.events_with(8, "copy_script_finished");

    let earlier_remark = written_remark("Name the cursor", None, None);
    let new_remark = written_remark("Mention the cursor", None, None);
    assert_eq!(shown_while_open.remarks, []);
    assert_eq!(
        shown_when_abandoned.remarks,
        std::slice::from_ref(&earlier_remark)
    );
    assert_eq!(
        shown_with_a_new_remark.remarks,
        [earlier_remark.clone(), new_remark.clone()]
    );
    assert_eq!(
        remarks_given_to(&events, 3),
        std::slice::from_ref(&earlier_remark)
    );
    assert_eq!(remarks_given_to(&events, 4), [earlier_remark, new_remark]);
    assert!(
        stage
            .prompt_of_turn(SCRIPTED_AGENT, 2)
            .contains("\n\nRemarks:\n1. Name the cursor\n2. Mention the cursor\n\n")
    );
}

#[tokio::test]
async fn done_task_whose_branch_or_copy_is_not_ready_is_refused_and_nothing_is_changed() {
    let stage = stage_with_one_agent();
    let repository = stage.repository();
    let own_directory = stage.root().join("own-copy");
    let mut client = client_with_the_project(&stage).await;
    let task = done_task(&stage, &mut client).await;

    let without_remarks = refusal_to_reopen(&stage, &task, None);
    add_remark(&mut client, &task, "Name the cursor").await;
    let with_an_unknown_template = refusal_to_reopen(&stage, &task, Some("ghost"));
    soon(client.remove_copy(&task, false)).await.unwrap();
    git(&repository, &["branch", "--move", BRANCH, "renamed"]);
    let with_a_renamed_branch = refusal_to_reopen(&stage, &task, None);
    git(&repository, &["branch", "--move", "renamed", BRANCH]);
    git(
        &repository,
        &[
            "worktree",
            "add",
            "--quiet",
            own_directory.to_str().unwrap(),
            BRANCH,
        ],
    );
    let with_a_branch_open_elsewhere = refusal_to_reopen(&stage, &task, None);
    git(
        &repository,
        &["worktree", "remove", own_directory.to_str().unwrap()],
    );
    let_the_script_wait_for_a_file(&stage, "setup");
    created_task_on(&mut client, "feature", Some(BRANCH)).await;
    let beside_an_open_task = refusal_to_reopen(&stage, &task, None);
    write(&file_that_ends_the_script(&stage), "");
    let events = stage.events_with(3, "copy_script_finished");

    assert_eq!(
        without_remarks,
        "task web/1 has no remarks: add what the next task is to work on and reopen it then"
    );
    assert!(
        with_an_unknown_template.contains("ghost"),
        "{with_an_unknown_template}"
    );
    assert_eq!(
        with_a_renamed_branch,
        format!("there is no local branch {BRANCH} in the repository")
    );
    assert_eq!(
        with_a_branch_open_elsewhere,
        format!(
            "branch {BRANCH} is open in {}: switch that directory to another branch first",
            own_directory.display()
        )
    );
    assert_eq!(
        beside_an_open_task,
        format!("branch {BRANCH} belongs to task web/2, which is not closed")
    );
    let created: Vec<Option<ContinuedTask>> = events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::TaskCreated { continues, .. } => Some(continues.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(created, [None, None]);
}

#[tokio::test]
async fn task_that_is_not_closed_or_never_had_a_branch_is_refused() {
    let stage = stage_with_one_agent();
    let mut client = client_with_the_project(&stage).await;

    stage.write_project_config("[worktree]\ncopy = [\"local.toml\"]\n");
    let without_a_copy = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "copy_setup_failed");
    let of_an_open_task = refusal_to_reopen(&stage, &without_a_copy, None);
    soon(client.abandon_task(&without_a_copy)).await.unwrap();
    stage.events_with(2, "copy_script_finished");
    let of_a_task_without_a_branch = refusal_to_reopen(&stage, &without_a_copy, None);

    let_the_script_wait_for_a_file(&stage, "teardown");
    let done = created_task(&mut client, "feature").await;
    stage.events_with(1, "task_closed");
    stage.events_when("the end of the second task", |events| {
        outcomes(events).contains(&(Some(2), TaskOutcome::Done))
    });
    add_remark(&mut client, &done, "Name the cursor").await;
    let during_the_teardown = refusal_to_reopen(&stage, &done, None);
    let copy_during_the_teardown = directory_of_the_copy_of(&stage, 2).exists();
    write(&file_that_ends_the_script(&stage), "");
    stage.events_with(4, "copy_script_finished");
    let of_a_missing_task = refusal_to_reopen(
        &stage,
        &TaskAddress {
            task: 9,
            ..done.clone()
        },
        None,
    );

    assert_eq!(
        of_an_open_task,
        "task web/1 is not closed: only a closed task can be reopened"
    );
    assert_eq!(
        of_a_task_without_a_branch,
        "task web/1 has no branch to go on with: it was closed before its copy was created"
    );
    assert_eq!(
        during_the_teardown,
        "task web/2 runs a turn, a gate or a script of its copy now: stop it or wait"
    );
    assert!(copy_during_the_teardown);
    assert_eq!(of_a_missing_task, "there is no task web/9");
    assert_eq!(
        events_named(&stage.events_of_the_task(), "task_created").len(),
        2
    );
}

#[tokio::test]
async fn copy_that_is_gone_before_the_reopening_is_no_obstacle() {
    for is_removed_by_the_daemon in [true, false] {
        let stage = stage_with_one_agent();
        let mut client = client_with_the_project(&stage).await;
        let task = done_task_with_a_remark(&stage, &mut client).await;
        let copy = stage.copy_directory();
        if is_removed_by_the_daemon {
            soon(client.remove_copy(&task, false)).await.unwrap();
        } else {
            fs::remove_dir_all(&copy).unwrap();
        }

        soon(client.reopen_task(&task, None, false)).await.unwrap();
        let events = stage.events_with(2, "task_closed");

        assert_eq!(
            removed_copies(&events),
            [(Some(1), copy.display().to_string())],
            "removed by the daemon: {is_removed_by_the_daemon}"
        );
        assert_eq!(
            outcomes(&events),
            [(Some(1), TaskOutcome::Done), (Some(2), TaskOutcome::Done)]
        );
    }
}

#[tokio::test]
async fn replacement_of_the_copy_cut_by_a_restart_is_finished_and_recorded_once() {
    let mut stage = stage_with_one_agent();
    let mut client = client_with_the_project(&stage).await;
    let task = done_task_with_a_remark(&stage, &mut client).await;
    let old_copy = stage.copy_directory();
    let new_copy = directory_of_the_copy_of(&stage, 2);
    let_the_script_wait_for_a_file(&stage, "setup");
    soon(client.reopen_task(&task, None, false)).await.unwrap();
    wait_until("the creation of the new copy", || {
        new_copy.join("feature.txt").exists()
    });

    let old_copy_is_gone_before_the_restart = !old_copy.exists();
    let removals_before_the_restart = removed_copies(&stage.events_of_the_task());
    stage.kill_daemon();
    write(&file_that_ends_the_script(&stage), "");
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let events = stage.events_with(2, "task_closed");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert!(old_copy_is_gone_before_the_restart);
    assert_eq!(removals_before_the_restart, []);
    assert_eq!(
        removed_copies(&events),
        [(Some(1), old_copy.display().to_string())]
    );
    assert_eq!(events_named(&events, "copy_created").len(), 2);
    assert_eq!(
        outcomes(&events),
        [(Some(1), TaskOutcome::Done), (Some(2), TaskOutcome::Done)]
    );
    assert_eq!((shown.copy, shown.continued_by), (None, Some(2)));
    assert_starts_with(
        &stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        &format!(
            "The task continues task 1 on branch `{BRANCH}`, which already holds its work. \
             The human left remarks on that work, this task is to deal with them.\n\n\
             Remarks:\n\
             1. Name the cursor\n\n\
             Steps passed by the earlier tasks:\n\
             - task 1, `implement`: The cursor is drafted.\n\n\
             Changes of the working copy since commit `"
        ),
    );
}

#[tokio::test]
async fn copy_that_cannot_be_removed_stays_whole_and_the_human_tries_again() {
    let stage = stage_with_one_agent();
    let repository = stage.repository();
    let mut client = client_with_the_project(&stage).await;
    let task = done_task_with_a_remark(&stage, &mut client).await;
    let old_copy = stage.copy_directory();
    let draft = old_copy.join("draft.txt");
    let retry = ChosenAnswer::Option("retry".to_owned());
    git(
        &repository,
        &["worktree", "lock", old_copy.to_str().unwrap()],
    );

    let next_task = address_of(&soon(client.reopen_task(&task, None, false)).await.unwrap());
    stage.events_with_attention(1, "copy_setup_failed");
    let locked = only_attention_item(&mut client).await;
    git(
        &repository,
        &["worktree", "unlock", old_copy.to_str().unwrap()],
    );
    write(&draft, "written after the reopening\n");
    soon(client.answer_attention(&next_task, locked.number, retry.clone()))
        .await
        .unwrap();
    let events_with_a_draft = stage.events_with_attention(2, "copy_setup_failed");
    let with_a_draft = only_attention_item(&mut client).await;
    let draft_after_the_failure = fs::read_to_string(&draft).unwrap();
    fs::remove_file(&draft).unwrap();
    soon(client.answer_attention(&next_task, with_a_draft.number, retry))
        .await
        .unwrap();
    let events = stage.events_with(2, "task_closed");

    assert!(
        locked
            .output
            .as_ref()
            .is_some_and(|output| output.starts_with(
                "the working copy of the earlier task could not be removed: git worktree remove"
            )),
        "{locked:?}"
    );
    assert!(
        with_a_draft
            .output
            .as_ref()
            .is_some_and(|output| output.starts_with(
                "the working copy of the earlier task could not be removed: \
                 the working copy of task 1 has changed since it was saved in \
                 refs/checkpoints/1/before-reopening-"
            )),
        "{with_a_draft:?}"
    );
    assert_eq!(draft_after_the_failure, "written after the reopening\n");
    assert_eq!(removed_copies(&events_with_a_draft), []);
    assert_eq!(
        removed_copies(&events),
        [(Some(1), old_copy.display().to_string())]
    );
    assert_eq!(
        outcomes(&events),
        [(Some(1), TaskOutcome::Done), (Some(2), TaskOutcome::Done)]
    );
}

struct ReopeningStoppedByAHalfRemovedCopy {
    task: TaskAddress,
    next_task: TaskAddress,
    old_copy: PathBuf,
    attention: ListedAttention,
}

async fn reopening_stopped_by_a_copy_without(
    lost_file: &str,
    stage: &TaskStage,
    client: &mut OperatorClient,
) -> ReopeningStoppedByAHalfRemovedCopy {
    let repository = stage.repository();
    let task = done_task_with_a_remark(stage, client).await;
    let old_copy = stage.copy_directory();
    let path_of_the_copy = old_copy.to_str().unwrap();
    git(&repository, &["worktree", "lock", path_of_the_copy]);
    let next_task = address_of(&soon(client.reopen_task(&task, None, false)).await.unwrap());
    stage.events_with_attention(1, "copy_setup_failed");
    let locked = only_attention_item(client).await;
    git(&repository, &["worktree", "unlock", path_of_the_copy]);
    fs::remove_file(old_copy.join(lost_file)).unwrap();
    try_again(client, &next_task, &locked).await;
    stage.events_with_attention(2, "copy_setup_failed");
    let attention = only_attention_item(client).await;
    ReopeningStoppedByAHalfRemovedCopy {
        task,
        next_task,
        old_copy,
        attention,
    }
}

async fn try_again(client: &mut OperatorClient, task: &TaskAddress, attention: &ListedAttention) {
    soon(client.answer_attention(
        task,
        attention.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
}

fn assert_the_new_task_is_done_and_the_old_copy_removed_once(stage: &TaskStage, old_copy: &Path) {
    let events = stage.events_with(2, "task_closed");
    assert_eq!(
        removed_copies(&events),
        [(Some(1), old_copy.display().to_string())]
    );
    assert_eq!(
        outcomes(&events),
        [(Some(1), TaskOutcome::Done), (Some(2), TaskOutcome::Done)]
    );
    assert_eq!(
        git(
            &stage.repository(),
            &["show", &format!("{BRANCH}:feature.txt")]
        ),
        "cursor"
    );
}

#[tokio::test]
async fn copy_left_half_removed_is_dropped_by_the_human_and_the_new_task_goes_on() {
    let stage = stage_with_one_agent();
    let mut client = client_with_the_project(&stage).await;
    let stopped = reopening_stopped_by_a_copy_without("feature.txt", &stage, &mut client).await;

    soon(client.remove_copy(&stopped.task, true)).await.unwrap();
    try_again(&mut client, &stopped.next_task, &stopped.attention).await;

    assert!(
        stopped
            .attention
            .output
            .as_ref()
            .is_some_and(|output| output.contains("the working copy of task 1 has changed")),
        "{:?}",
        stopped.attention
    );
    assert_the_new_task_is_done_and_the_old_copy_removed_once(&stage, &stopped.old_copy);
}

#[tokio::test]
async fn copy_that_git_no_longer_knows_is_deleted_by_the_human_and_the_new_task_goes_on() {
    let stage = stage_with_one_agent();
    let mut client = client_with_the_project(&stage).await;
    let stopped = reopening_stopped_by_a_copy_without(".git", &stage, &mut client).await;

    let refusal_to_remove = refusal_of(soon(client.remove_copy(&stopped.task, true)).await);
    let refusal_to_list = refusal_of(soon(client.list_copies(PROJECT)).await);
    fs::remove_dir_all(&stopped.old_copy).unwrap();
    try_again(&mut client, &stopped.next_task, &stopped.attention).await;

    let place_and_reason = format!(
        "failed in {}: fatal: not a git repository",
        stopped.old_copy.display()
    );
    for refusal in [
        stopped.attention.output.as_ref().unwrap(),
        &refusal_to_remove,
        &refusal_to_list,
    ] {
        assert!(refusal.contains(&place_and_reason), "{refusal}");
    }
    assert_the_new_task_is_done_and_the_old_copy_removed_once(&stage, &stopped.old_copy);
}
