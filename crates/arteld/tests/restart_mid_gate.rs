mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{Event, EventKind, TaskOutcome};
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{TaskStage, events_named, names_of};

fn outcomes_of_closed_tasks(events: &[Event]) -> Vec<TaskOutcome> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::TaskClosed { outcome, .. } => Some(outcome),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn gate_interrupted_by_the_restart_runs_again_as_the_same_attempt() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let leave_to_pass = stage.root().join("gate-may-pass");
    let command = format!("test -f {} || sleep 600", leave_to_pass.display());
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Make the gate pass.\"\ngate = [{command:?}]\nbase_gate = false\n"
        ),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "gate_started");

    stage.kill_daemon();
    fs::write(&leave_to_pass, "").unwrap();
    stage.start_daemon_again();
    let events = stage.events_with(1, "task_closed");

    let names = names_of(&events);
    let starts_of_the_gate: Vec<(Option<u64>, &str)> = events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::GateStarted { command, .. } => {
                Some((event.occurrence.attempt, command.as_str()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        starts_of_the_gate,
        [(Some(1), command.as_str()), (Some(1), command.as_str())],
        "{names:#?}"
    );
    let results_of_the_gate: Vec<(Option<u64>, &EventKind)> = events
        .iter()
        .filter(|event| {
            matches!(
                event.occurrence.kind,
                EventKind::GateCommandFinished { .. } | EventKind::GateFinished { .. }
            )
        })
        .map(|event| (event.occurrence.attempt, &event.occurrence.kind))
        .collect();
    assert_eq!(
        results_of_the_gate,
        [
            (
                Some(1),
                &EventKind::GateCommandFinished {
                    command: command.clone(),
                    exit_code: Some(0),
                    timed_out: false,
                }
            ),
            (Some(1), &EventKind::GateFinished { passed: true }),
        ],
        "{names:#?}"
    );
    assert_eq!(events_named(&events, "turn_started").len(), 1, "{names:#?}");
    assert_eq!(
        events_named(&events, "ready_signalled").len(),
        1,
        "{names:#?}"
    );
    assert_eq!(
        outcomes_of_closed_tasks(&events),
        [TaskOutcome::Done],
        "{names:#?}"
    );
}
