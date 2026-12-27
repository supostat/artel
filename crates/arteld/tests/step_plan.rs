mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};

use artel_proto::{
    ClientError, Event, EventKind, GateState, ListedTask, OperatorClient, ShownGate, TaskAddress,
};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, refusal_of, soon, step_of,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named};

const RED_GATE_BEFORE_A_REVIEW: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
gate = ["false"]
base_gate = false
max_attempts = 1

[[step]]
id = "review"
instruction = "Review the feature."
"#;

fn stage_with(scenario: &str, steps: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", steps);
    stage
}

fn stage_with_a_check_until_a_file(scenario: &str, check: &str) -> TaskStage {
    let stage = stage_with(scenario, "");
    let command = format!(
        "until test -f '{}'; do sleep 0.05; done",
        stage.root().join("check-may-end").display()
    );
    stage.write_workflow(
        "feature",
        &format!(
            r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
{check} = [{command:?}]
base_gate = false

[[step]]
id = "review"
instruction = "Review the feature."
"#
        ),
    );
    stage
}

fn plan_file(stage: &TaskStage) -> PathBuf {
    stage.root().join("plan.toml")
}

async fn printed_steps(client: &mut OperatorClient, task: &TaskAddress) -> String {
    soon(client.print_steps(task)).await.unwrap()
}

async fn change_steps(
    client: &mut OperatorClient,
    task: &TaskAddress,
    before: &str,
    after: &str,
) -> Result<ListedTask, ClientError> {
    let printed = printed_steps(client, task).await;
    assert!(printed.contains(before), "no {before} in {printed}");
    let plan = printed.replacen(before, after, 1);
    soon(client.change_steps(task, Path::new("/plans/plan.toml"), &plan)).await
}

async fn gate_of_the_first_step(client: &mut OperatorClient, task: &TaskAddress) -> ShownGate {
    let shown = soon(client.show_task(task)).await.unwrap();
    shown.steps[0].gate.clone().unwrap()
}

fn shown_gate(command: &str, state: GateState, attempt: Option<u64>) -> ShownGate {
    ShownGate {
        commands: vec![command.to_owned()],
        state,
        attempt,
    }
}

fn started_gates(events: &[Event]) -> Vec<(&str, Option<u64>)> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::GateStarted { command, .. } => {
                Some((command.as_str(), event.occurrence.attempt))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn gate_changed_during_a_turn_runs_after_the_turn() {
    let stage = stage_with("turn-until-a-file", RED_GATE_BEFORE_A_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");

    let changed = change_steps(&mut client, &task, "\"false\"", "\"echo green\"")
        .await
        .unwrap();
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
    let events = stage.events_with(1, "step_passed");

    assert_eq!(step_of(&changed), Some("implement"));
    assert_eq!(started_gates(&events), [("echo green", Some(1))]);
    assert_eq!(events_named(&events, "turn_interrupted").len(), 0);
}

#[tokio::test]
async fn gate_that_runs_keeps_the_current_step_from_a_change_but_not_the_later_ones() {
    let stage = stage_with_a_check_until_a_file("step-done-three-times", "gate");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "gate_started");

    let refusal =
        refusal_of(change_steps(&mut client, &task, "max_attempts = 3", "max_attempts = 4").await);
    let events_after_the_refusal = stage.events_of_the_task();
    change_steps(
        &mut client,
        &task,
        "\"Review the feature.\"",
        "\"Review it again.\"",
    )
    .await
    .unwrap();
    let gate_after_the_change_of_a_later_step = gate_of_the_first_step(&mut client, &task).await;
    soon(client.stop_task(&task)).await.unwrap();
    change_steps(
        &mut client,
        &task,
        "gate = [\"until",
        "gate = [\"echo green\", \"until",
    )
    .await
    .unwrap();
    let changed_gate = gate_of_the_first_step(&mut client, &task).await;
    fs::write(stage.root().join("check-may-end"), "").unwrap();
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_started");

    assert_eq!(
        refusal,
        "step `implement` runs its gate or its quick check now and cannot be changed: \
         stop it with `artel task stop web/1` or wait, then pass the plan again"
    );
    assert_eq!(
        events_named(&events_after_the_refusal, "steps_changed").len(),
        0
    );
    assert_eq!(
        gate_after_the_change_of_a_later_step.state,
        GateState::Running
    );
    assert_eq!(
        (changed_gate.state, changed_gate.attempt),
        (GateState::NotRun, None)
    );
    let first_command_of_the_changed_gate = started_gates(&events)[1].0;
    assert_eq!(first_command_of_the_changed_gate, "echo green");
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(prompt.contains("Review it again."), "{prompt}");
}

#[tokio::test]
async fn quick_check_that_runs_keeps_the_current_step_from_a_change_until_it_is_stopped() {
    let stage = stage_with_a_check_until_a_file("three_turns", "quick");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "check_command_started");

    let refusal =
        refusal_of(change_steps(&mut client, &task, "gate = []", "gate = [\"true\"]").await);
    soon(client.stop_task(&task)).await.unwrap();
    change_steps(&mut client, &task, "gate = []", "gate = [\"true\"]")
        .await
        .unwrap();
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    assert!(
        refusal.contains("cannot be changed") && refusal.contains("`artel task stop web/1`"),
        "{refusal}"
    );
    assert_eq!(started_gates(&events), [("true", Some(1))]);
}

#[tokio::test]
async fn gate_that_waits_for_the_end_of_a_pause_is_changed_and_runs_only_after_it() {
    let mut stage = stage_with("turn-until-a-file", RED_GATE_BEFORE_A_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");
    soon(client.pause_task(&task)).await.unwrap();
    fs::write(stage.copy_directory().join("turn-may-end"), "").unwrap();
    stage.events_with(1, "turn_ended");

    change_steps(&mut client, &task, "\"false\"", "\"echo green\"")
        .await
        .unwrap();
    stage.stop_daemon();
    stage.start_daemon_again();
    let events_on_pause = stage.events_of_the_task();
    let mut client = client_after_a_restart(&stage).await;
    soon(client.resume_task(&task)).await.unwrap();
    let events = stage.events_with(1, "step_passed");

    assert_eq!(started_gates(&events_on_pause), []);
    assert_eq!(started_gates(&events), [("echo green", Some(1))]);
}

#[tokio::test]
async fn result_of_a_gate_is_not_shown_for_the_gate_that_replaced_it() {
    let mut stage = stage_with("step-done-three-times", RED_GATE_BEFORE_A_REVIEW);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "attempt_ceiling");

    let red_gate = gate_of_the_first_step(&mut client, &task).await;
    change_steps(&mut client, &task, "\"Review the", "\"Look at the")
        .await
        .unwrap();
    let gate_after_the_change_of_another_step = gate_of_the_first_step(&mut client, &task).await;
    change_steps(&mut client, &task, "\"false\"", "\"true\"")
        .await
        .unwrap();
    let changed_gate = gate_of_the_first_step(&mut client, &task).await;
    stage.stop_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let gate_after_the_restart = gate_of_the_first_step(&mut client, &task).await;
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "step_passed");
    let green_gate = gate_of_the_first_step(&mut client, &task).await;

    assert_eq!(red_gate, shown_gate("false", GateState::Failed, Some(1)));
    assert_eq!(gate_after_the_change_of_another_step, red_gate);
    assert_eq!(changed_gate, shown_gate("true", GateState::NotRun, None));
    assert_eq!(gate_after_the_restart, changed_gate);
    assert_eq!(green_gate, shown_gate("true", GateState::Passed, Some(2)));
}

#[tokio::test]
async fn refused_plan_changes_nothing_and_a_file_beside_the_plan_gives_the_instruction() {
    let stage = stage_with("turn-until-a-file", RED_GATE_BEFORE_A_REVIEW);
    fs::write(stage.root().join("review.md"), "Review every line.").unwrap();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let printed = printed_steps(&mut client, &task).await;
    let plan_with_a_file = printed.replace("\"Review the feature.\"", "\"review.md\"");
    let plan_with_an_unknown_role = printed.clone()
        + "\n[[step]]\nid = \"test\"\ninstruction = \"Test it.\"\nrole = \"tester\"\n";

    let without_a_directory = refusal_of(
        soon(client.change_steps(&task, Path::new("plan.toml"), &plan_with_a_file)).await,
    );
    let unknown_role = refusal_of(
        soon(client.change_steps(&task, &plan_file(&stage), &plan_with_an_unknown_role)).await,
    );
    let events_after_the_refusals = stage.events_of_the_task();
    soon(client.change_steps(&task, &plan_file(&stage), &plan_with_a_file))
        .await
        .unwrap();
    let outdated = refusal_of(soon(client.change_steps(&task, &plan_file(&stage), &printed)).await);
    let printed_after_the_change = printed_steps(&mut client, &task).await;

    assert_eq!(
        without_a_directory,
        "path plan.toml of the plan is not absolute"
    );
    assert!(
        unknown_role.contains("names role `tester`"),
        "{unknown_role}"
    );
    assert_eq!(
        events_named(&events_after_the_refusals, "steps_changed").len(),
        0
    );
    assert_eq!(
        outdated,
        "the steps of task 1 have changed since this plan was printed: \
         print them again with `artel task steps` and repeat the change"
    );
    assert!(
        printed_after_the_change.contains("instruction = \"Review every line.\""),
        "{printed_after_the_change}"
    );
}
