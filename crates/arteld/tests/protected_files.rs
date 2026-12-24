mod daemon_stage;
mod task_client;
mod task_stage;

use std::time::Duration;

use artel_proto::{ChosenAnswer, Event, EventKind, OperatorClient, RestorePoint, TaskAddress};
use daemon_stage::git;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of};

const PROTECTED_TESTS: &str = "[gate]\nprotect = [\"tests/**\"]\n";

const TWO_STEPS: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["test -f tests/login.txt"]
max_attempts = 1

[[step]]
id = "describe"
instruction = "Describe what you did."
mode = "dialog"
"#;

const APPROVED_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
approve = true
"#;

const QUESTION_OF_THE_STOP: &str =
    "Protected files changed: tests/login.txt. Accept this and pass step `implement`?";

fn stage_with(scenario: &str, project_config: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.commit_into_repository("tests/login.txt", "strict\n");
    stage.write_project_config(project_config);
    stage.write_workflow("feature", steps);
    stage
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

async fn task_after_its_ready_signal(stage: &TaskStage) -> (OperatorClient, TaskAddress) {
    let mut client = client_with_the_project(stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    (client, task)
}

fn files_found_by_the_checks(events: &[Event]) -> Vec<Vec<String>> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::StepChecked {
                protected_files, ..
            } => Some(protected_files.clone()),
            _ => None,
        })
        .collect()
}

fn commit_of_the_only_check(events: &[Event]) -> String {
    let [check] = events_named(events, "step_checked")[..] else {
        panic!("one check is written: {:#?}", names_of(events));
    };
    let EventKind::StepChecked { commit, .. } = &check.occurrence.kind else {
        panic!("not a check of a step");
    };
    commit.clone()
}

#[tokio::test]
async fn committed_change_of_a_protected_file_stops_the_step_until_the_rejected_change_is_undone() {
    let stage = stage_with("protected-file-edits", PROTECTED_TESTS, TWO_STEPS);
    let (mut client, task) = task_after_its_ready_signal(&stage).await;
    let events_until_the_stop = stage.events_with_attention(1, "gate_protection");
    let stop = only_attention_item(&mut client).await;

    soon(client.answer_attention(&task, stop.number, answer("reject")))
        .await
        .unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    assert_eq!(stop.question, QUESTION_OF_THE_STOP);
    assert!(events_named(&events_until_the_stop, "step_passed").is_empty());
    assert_eq!(
        files_found_by_the_checks(&events),
        [vec!["tests/login.txt".to_owned()], Vec::new()]
    );
    assert!(
        stage
            .prompt_of_turn(SCRIPTED_AGENT, 2)
            .contains("- tests/login.txt")
    );
    assert_eq!(events_named(&events, "gate_finished").len(), 2);
}

#[tokio::test]
async fn stop_outlives_a_restart_and_the_accepted_change_is_not_asked_about_again() {
    let mut stage = stage_with("protected-file-edits", PROTECTED_TESTS, TWO_STEPS);
    let (_, task) = task_after_its_ready_signal(&stage).await;
    stage.events_with_attention(1, "gate_protection");

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let stop = only_attention_item(&mut client).await;
    soon(client.answer_attention(&task, stop.number, answer("accept")))
        .await
        .unwrap();
    stage.events_with(2, "step_entered");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(stop.question, QUESTION_OF_THE_STOP);
    assert_eq!(
        files_found_by_the_checks(&events),
        [vec!["tests/login.txt".to_owned()], Vec::new()]
    );
}

#[tokio::test]
async fn restore_of_the_copy_does_not_move_the_comparison_point() {
    let stage = stage_with("protected-file-edits", PROTECTED_TESTS, TWO_STEPS);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");

    soon(client.restore_task(&task, RestorePoint::BeforeTurn(1)))
        .await
        .unwrap();
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    assert_eq!(files_found_by_the_checks(&events), [Vec::<String>::new()]);
}

#[tokio::test]
async fn approval_names_the_changed_files_and_the_commit_of_the_check_is_kept_under_a_reference() {
    let stage = stage_with("protected-file-edits", PROTECTED_TESTS, APPROVED_STEP);
    let (mut client, task) = task_after_its_ready_signal(&stage).await;
    stage.events_with_attention(1, "approval");
    let approval = only_attention_item(&mut client).await;

    soon(client.approve_step(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        approval.question,
        "Protected files changed: tests/login.txt. Approve step `implement`?"
    );
    let commits_of_the_checks = git(
        &stage.repository(),
        &[
            "for-each-ref",
            "--format=%(objectname)",
            "refs/checkpoints/1/step-check-*",
        ],
    );
    assert_eq!(commits_of_the_checks, commit_of_the_only_check(&events));
}

#[tokio::test]
async fn lost_comparison_point_holds_the_step_with_the_reason_instead_of_passing_it() {
    let stage = stage_with("lost-comparison-point", PROTECTED_TESTS, TWO_STEPS);
    let (mut client, task) = task_after_its_ready_signal(&stage).await;

    let reason = soon(async {
        loop {
            if let Some(reason) = client.show_task(&task).await.unwrap().stalled {
                return reason;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;

    assert!(
        reason.contains("could not be compared with the accepted state"),
        "{reason}"
    );
    let events = stage.events_of_the_task();
    assert_eq!(events_named(&events, "gate_finished").len(), 1);
    assert!(events_named(&events, "step_checked").is_empty());
    assert!(events_named(&events, "step_passed").is_empty());
}
