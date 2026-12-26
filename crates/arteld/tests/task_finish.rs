mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_core::data_directory::DataDirectory;
use artel_core::journal::Journal;
use artel_proto::{
    AttentionReason, BranchCommit, CheckedBranch, ChosenAnswer, Event, EventKind, Occurrence,
    ShownBranch, TaskOutcome,
};
use daemon_stage::git;
use jiff::Timestamp;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, names_of};

const BRANCH_OF_THE_TASK: &str = "task/1-add-the-cursor";

const STEP_WITH_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["test -f feature.txt"]
base_gate = false
"#;

const STEP_WITH_A_GATE_THAT_LEAVES_A_FILE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["echo checked > report.txt"]
base_gate = false
max_attempts = 1
"#;

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn files_found_by_the_branch_checks(events: &[Event]) -> Vec<Vec<String>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::BranchChecked(checked_branch) => Some(checked_branch.uncommitted.clone()),
            _ => None,
        })
        .collect()
}

fn files_found_by_the_step_checks(events: &[Event]) -> Vec<Option<Vec<String>>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::StepChecked { uncommitted, .. } => Some(uncommitted.clone()),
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

fn subjects_on_the_branch_of_the_task(stage: &TaskStage) -> String {
    git(
        &stage.repository(),
        &[
            "log",
            "--format=%an: %s",
            &format!("main..{BRANCH_OF_THE_TASK}"),
        ],
    )
}

fn branch_of_the_task_with(last_check: CheckedBranch) -> Option<ShownBranch> {
    Some(ShownBranch {
        name: BRANCH_OF_THE_TASK.to_owned(),
        last_check: Some(last_check),
        sync_refused: false,
    })
}

fn record_late_results_of_the_checks(stage: &TaskStage) {
    let file_of_an_earlier_state = "draft.txt".to_owned();
    let project_directory = DataDirectory::at(stage.stage.data_directory())
        .project_directory(PROJECT)
        .unwrap();
    let mut journal = Journal::open(&project_directory, Timestamp::now()).unwrap();
    for late_result in [
        EventKind::BranchChecked(CheckedBranch {
            uncommitted: vec![file_of_an_earlier_state.clone()],
            ..CheckedBranch::default()
        }),
        EventKind::StepChecked {
            commit: "0".repeat(40),
            protected_files: Vec::new(),
            uncommitted: Some(vec![file_of_an_earlier_state]),
        },
    ] {
        let mut occurrence = Occurrence::new(Timestamp::now(), late_result);
        occurrence.task = Some(1);
        journal.append(occurrence).unwrap();
    }
}

#[tokio::test]
async fn forgotten_commit_comes_back_to_the_agent_and_the_task_closes_with_its_work_committed() {
    let stage = stage_with("forgotten-commit", STEP_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        files_found_by_the_branch_checks(&events),
        [vec!["feature.txt".to_owned()], Vec::new()]
    );
    assert_eq!(files_found_by_the_step_checks(&events), [Some(Vec::new())]);
    assert_eq!(events_named(&events, "gate_finished").len(), 1);
    assert!(events_named(&events, "attention_raised").is_empty());
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        format!(
            "The task ends when all its work is committed on branch `{BRANCH_OF_THE_TASK}`. \
             This is not so yet.\n\n\
             These files are not committed:\n\
             - feature.txt\n\n\
             Commit what belongs to the task and remove what does not.\n\n\
             After that signal again that the step is ready."
        )
    );
    assert_eq!(
        subjects_on_the_branch_of_the_task(&stage),
        "Agent: Add the cursor"
    );
    assert_eq!(
        shown.branch,
        branch_of_the_task_with(CheckedBranch {
            current_branch: Some(BRANCH_OF_THE_TASK.to_owned()),
            commits: vec![BranchCommit {
                commit: git(&stage.repository(), &["rev-parse", BRANCH_OF_THE_TASK]),
                author: "Agent".to_owned(),
                subject: "Add the cursor".to_owned(),
                earlier: false,
            }],
            ..CheckedBranch::default()
        })
    );
}

#[tokio::test]
async fn file_left_by_the_gate_comes_back_to_the_agent_and_the_gate_runs_beyond_its_limit() {
    let stage = stage_with("file-left-by-the-gate", STEP_WITH_A_GATE_THAT_LEAVES_A_FILE);
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(
        files_found_by_the_branch_checks(&events),
        [Vec::<String>::new(), Vec::new()]
    );
    assert_eq!(
        files_found_by_the_step_checks(&events),
        [Some(vec!["report.txt".to_owned()]), Some(Vec::new())]
    );
    assert_eq!(events_named(&events, "gate_finished").len(), 2);
    assert!(events_named(&events, "attention_raised").is_empty());
    assert_eq!(
        subjects_on_the_branch_of_the_task(&stage),
        "Agent: Ignore the report\nAgent: Add the cursor"
    );
}

#[tokio::test]
async fn work_that_is_never_committed_waits_for_the_human_across_a_restart_and_can_be_accepted() {
    let mut stage = stage_with("work-never-committed", STEP_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events_before_the_restart = stage.events_with_attention(1, "branch_not_ready");
    let item_before_the_restart = only_attention_item(&mut client).await;
    let shown_before_the_restart = soon(client.show_task(&task)).await.unwrap();

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let item_after_the_restart = only_attention_item(&mut client).await;
    let shown_after_the_restart = soon(client.show_task(&task)).await.unwrap();
    let names_while_waiting = names_of(&stage.events_since_the_last_start_of_the_daemon());
    soon(client.answer_attention(
        &task,
        item_after_the_restart.number,
        ChosenAnswer::Option("accept".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");
    let shown_after_the_closing = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(
        files_found_by_the_branch_checks(&events_before_the_restart),
        vec![vec!["feature.txt".to_owned()]; 3]
    );
    assert!(events_named(&events_before_the_restart, "gate_started").is_empty());
    assert_eq!(
        item_before_the_restart.reason,
        AttentionReason::BranchNotReady
    );
    assert_eq!(
        item_before_the_restart.question,
        "Files not committed: feature.txt. Accept this and go on with step `implement`?"
    );
    assert_eq!(item_after_the_restart, item_before_the_restart);
    assert_eq!(shown_after_the_restart, shown_before_the_restart);
    assert_eq!(names_while_waiting, ["daemon_started"]);
    assert_eq!(outcome_of_the_task(&events), Some(TaskOutcome::Done));
    assert_eq!(events_named(&events, "attention_raised").len(), 1);
    assert_eq!(subjects_on_the_branch_of_the_task(&stage), "");
    assert_eq!(
        fs::read_to_string(stage.copy_directory().join("feature.txt")).unwrap(),
        "cursor\n"
    );
    assert_eq!(
        shown_after_the_closing.branch,
        branch_of_the_task_with(CheckedBranch {
            current_branch: Some(BRANCH_OF_THE_TASK.to_owned()),
            uncommitted: vec!["feature.txt".to_owned()],
            ..CheckedBranch::default()
        })
    );
}

#[tokio::test]
async fn late_results_of_the_checks_do_not_replace_the_shown_state_of_the_branch() {
    let mut stage = stage_with("forgotten-commit", STEP_WITH_A_GATE);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(2, "copy_script_finished");
    let shown_before_the_late_results = soon(client.show_task(&task)).await.unwrap();

    stage.kill_daemon();
    record_late_results_of_the_checks(&stage);
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let shown_after_the_late_results = soon(client.show_task(&task)).await.unwrap();

    assert_eq!(events_named(&stage.events(), "branch_checked").len(), 3);
    assert_eq!(shown_after_the_late_results, shown_before_the_late_results);
}
