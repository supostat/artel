mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{AttentionReason, Event, EventKind, GateState, StepProgress};
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of, process_is_alive, wait_until};

fn stage() -> TaskStage {
    TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns")
}

fn command_that_hangs_with_its_child(stage: &TaskStage) -> String {
    format!(
        "echo checking; bash -c 'set -m; sleep 300 & echo $! > {}; wait'",
        stage.root().join("gate-child.pid").display()
    )
}

fn step_with_the_gate(command: &str, more_fields: &str) -> String {
    format!(
        "[[step]]\nid = \"implement\"\ninstruction = \"Make the gate pass.\"\ngate = [{command:?}]\nbase_gate = false\n{more_fields}\n"
    )
}

fn shell_and_child_of_the_gate(stage: &TaskStage, events: &[Event]) -> (u32, u32) {
    let EventKind::GateStarted { pid: shell, .. } =
        events_named(events, "gate_started")[0].occurrence.kind
    else {
        panic!("not a start of a gate command");
    };
    let child = fs::read_to_string(stage.root().join("gate-child.pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    (shell, child)
}

fn assert_the_command_timed_out(stage: &TaskStage, events: &[Event], command: &str) {
    let [command_finished] = events_named(events, "gate_command_finished")[..] else {
        panic!("the command ended once: {:#?}", names_of(events));
    };
    assert_eq!(
        command_finished.occurrence.kind,
        EventKind::GateCommandFinished {
            command: command.to_owned(),
            exit_code: None,
            timed_out: true,
        }
    );
    assert_eq!(command_finished.occurrence.attempt, Some(1));
    assert_eq!(stage.body_text(command_finished), "checking\n");
    let (shell, child) = shell_and_child_of_the_gate(stage, events);
    wait_until("the processes of the gate to end", || {
        !process_is_alive(shell) && !process_is_alive(child)
    });
}

#[tokio::test]
async fn limit_of_the_project_ends_the_command_with_its_children_and_spends_the_attempt() {
    let stage = stage();
    let command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config("[gate]\ntimeout = \"2s\"\n");
    stage.write_workflow("feature", &step_with_the_gate(&command, ""));
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(2, "turn_ended");

    assert_the_command_timed_out(&stage, &events, &command);
    let [gate_finished] = events_named(&events, "gate_finished")[..] else {
        panic!("the gate ended once: {:#?}", names_of(&events));
    };
    assert_eq!(
        gate_finished.occurrence.kind,
        EventKind::GateFinished { passed: false }
    );
    assert_eq!(gate_finished.occurrence.attempt, Some(1));
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        format!(
            "Gate attempt 1 failed: `{command}` was stopped because it ran longer than its time \
             limit.\n\n\
             The end of its output:\n\
             checking\n\n\
             Fix the cause and signal again that the step is ready."
        )
    );
}

#[tokio::test]
async fn limit_of_the_step_wins_and_the_ceiling_names_it_with_the_end_of_the_output() {
    let stage = stage();
    let command = command_that_hangs_with_its_child(&stage);
    stage.write_project_config("[gate]\ntimeout = \"1h\"\n");
    stage.write_workflow(
        "feature",
        &step_with_the_gate(&command, "timeout = \"2s\"\nmax_attempts = 1"),
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with_attention(1, "attempt_ceiling");
    let ceiling = only_attention_item(&mut client).await;
    let shown = soon(client.show_task(&task)).await.unwrap();

    assert_the_command_timed_out(&stage, &events, &command);
    assert_eq!(ceiling.reason, AttentionReason::AttemptCeiling);
    assert_eq!(
        ceiling.rationale,
        Some(format!(
            "The last attempt failed: `{command}` was stopped because it ran longer than its \
             time limit."
        ))
    );
    assert_eq!(ceiling.output.as_deref(), Some("checking"));
    assert_eq!(shown.steps[0].progress, StepProgress::Current);
    let gate = shown.steps[0].gate.as_ref().unwrap();
    assert_eq!((gate.state, gate.attempt), (GateState::Failed, Some(1)));
}

#[tokio::test]
async fn limit_counts_for_each_command_of_the_gate_apart() {
    let stage = stage();
    stage.write_project_config("[gate]\ntimeout = \"5s\"\n");
    stage.write_workflow(
        "feature",
        r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["sleep 2", "sleep 2", "sleep 2"]
base_gate = false
"#,
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_finished");

    assert_eq!(events_named(&events, "gate_command_finished").len(), 3);
    assert_eq!(
        events_named(&events, "gate_finished")[0].occurrence.kind,
        EventKind::GateFinished { passed: true }
    );
}
