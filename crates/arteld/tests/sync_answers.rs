mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{
    AttentionReason, BranchLag, ChosenAnswer, Event, EventKind, OperatorClient, ShownBranch,
    SyncMethod, TaskAddress, TaskOutcome,
};
use daemon_stage::{Place, git};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{TaskStage, events_named, name_of, names_of};

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const APPROVED_STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
approve = true
"#;

const EVENTS_AROUND_AN_ANSWER: [&str; 9] = [
    "turn_started",
    "branch_checked",
    "branch_sync_started",
    "branch_sync_finished",
    "gate_finished",
    "attention_raised",
    "attention_resolved",
    "step_approved",
    "task_closed",
];

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn stage_that_asks_about_the_lag() -> TaskStage {
    let stage = stage_with("work-committed-at-once", STEP_WITH_A_GATE);
    let commit_to_main = stage.shell_command_committing_into_repository("main.txt", "from main");
    stage.write_project_config(&format!(
        "sync = \"ask\"\n[worktree]\nsetup = [{commit_to_main:?}]\n"
    ));
    stage
}

async fn answer(client: &mut OperatorClient, task: &TaskAddress, attention: u64, option: &str) {
    soon(client.answer_attention(task, attention, ChosenAnswer::Option(option.to_owned())))
        .await
        .unwrap();
}

async fn shown_branch_of(client: &mut OperatorClient, task: &TaskAddress) -> ShownBranch {
    soon(client.show_task(task)).await.unwrap().branch.unwrap()
}

fn order_around_the_answers(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .map(name_of)
        .filter(|name| EVENTS_AROUND_AN_ANSWER.contains(&name.as_str()))
        .collect()
}

fn started_syncs(events: &[Event]) -> Vec<(SyncMethod, String)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::BranchSyncStarted {
                method,
                main_commit,
                ..
            } => Some((*method, main_commit.clone())),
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
        main_commit: commit_of_main(stage),
        commits_behind: 1,
    })
}

fn commit_of_main(stage: &TaskStage) -> String {
    git(&stage.repository(), &["rev-parse", "main"])
}

fn commits_of_main_missing_on_the_branch(stage: &TaskStage) -> usize {
    git(
        &stage.repository(),
        &["rev-list", &format!("{BRANCH_OF_THE_TASK}..main")],
    )
    .lines()
    .count()
}

#[tokio::test]
async fn main_branch_that_moved_during_the_approval_is_taken_in_without_a_second_question() {
    let stage = stage_with("work-committed-at-once", APPROVED_STEP_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "approval");

    stage.commit_into_repository("main.txt", "from main\n");
    soon(client.approve_step(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");
    let shown_branch = shown_branch_of(&mut client, &task).await;

    assert_eq!(
        order_around_the_answers(&events),
        [
            "turn_started",
            "branch_checked",
            "gate_finished",
            "attention_raised",
            "step_approved",
            "attention_resolved",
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
        started_syncs(&events),
        [(SyncMethod::Rebase, commit_of_main(&stage))]
    );
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), 0);
    assert_eq!(shown_branch.last_check.unwrap().lag, None);
    assert!(!shown_branch.sync_refused);
}

#[tokio::test]
async fn approval_burnt_by_a_conflict_is_asked_for_again_and_the_accepted_lag_is_shown() {
    let stage = stage_with("conflict-never-resolved", APPROVED_STEP_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "approval");

    stage.commit_into_repository("feature.txt", "feed\n");
    soon(client.approve_step(&task)).await.unwrap();
    stage.events_with_attention(1, "branch_not_ready");
    let failed_sync = only_attention_item(&mut client).await;
    answer(&mut client, &task, failed_sync.number, "accept").await;
    let events_at_the_second_question = stage.events_with_attention(2, "approval");
    soon(client.approve_step(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");
    let shown_branch = shown_branch_of(&mut client, &task).await;

    assert!(events_named(&events_at_the_second_question, "task_closed").is_empty());
    assert_eq!(
        events_named(&events_at_the_second_question, "gate_finished").len(),
        2
    );
    assert_eq!(events_named(&events, "gate_finished").len(), 2);
    assert_eq!(started_syncs(&events).len(), 3);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        shown_branch.last_check.unwrap().lag,
        one_commit_behind(&stage)
    );
    assert!(shown_branch.sync_refused);
}

#[tokio::test]
async fn question_about_the_lag_survives_a_restart_and_the_sync_takes_in_the_main_branch_of_now() {
    let _place = Place::on_its_own();
    let mut stage = stage_that_asks_about_the_lag();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "branch_behind");
    let item_before_the_restart = only_attention_item(&mut client).await;
    let lag_at_the_question = one_commit_behind(&stage);
    let shown_branch = shown_branch_of(&mut client, &task).await;

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let item_after_the_restart = only_attention_item(&mut client).await;
    let names_while_waiting = names_of(&stage.events_since_the_last_start_of_the_daemon());
    stage.commit_into_repository("later.txt", "from main later\n");
    answer(&mut client, &task, item_after_the_restart.number, "merge").await;
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        item_before_the_restart.reason,
        AttentionReason::BranchBehind
    );
    assert_eq!(
        item_before_the_restart.question,
        format!(
            "Branch `{BRANCH_OF_THE_TASK}` is 1 commit behind the main branch. \
             Bring it up to date before step `implement` goes on?"
        )
    );
    assert_eq!(item_after_the_restart, item_before_the_restart);
    assert_eq!(names_while_waiting, ["daemon_started"]);
    assert_eq!(shown_branch.last_check.unwrap().lag, lag_at_the_question);
    assert!(!shown_branch.sync_refused);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        started_syncs(&events),
        [(SyncMethod::Merge, commit_of_main(&stage))]
    );
    assert_eq!(events_named(&events, "attention_raised").len(), 1);
    assert_eq!(events_named(&events, "turn_started").len(), 1);
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), 0);
}

#[tokio::test]
async fn refused_sync_leaves_the_branch_behind_and_is_shown_after_a_restart_too() {
    let mut stage = stage_that_asks_about_the_lag();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "branch_behind");
    let attention_item = only_attention_item(&mut client).await;

    answer(&mut client, &task, attention_item.number, "continue").await;
    let events = stage.events_with(2, "copy_script_finished");
    let shown_branch = shown_branch_of(&mut client, &task).await;
    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let shown_branch_after_the_restart = shown_branch_of(&mut client, &task).await;

    assert_eq!(
        order_around_the_answers(&events),
        [
            "turn_started",
            "branch_checked",
            "attention_raised",
            "attention_resolved",
            "gate_finished",
            "task_closed",
        ]
    );
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(commits_of_main_missing_on_the_branch(&stage), 1);
    assert_eq!(
        shown_branch.last_check.as_ref().unwrap().lag,
        one_commit_behind(&stage)
    );
    assert!(shown_branch.sync_refused);
    assert_eq!(shown_branch_after_the_restart, shown_branch);
}
