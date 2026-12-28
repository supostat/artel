mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{EventKind, GateState, MessageDelivery, StepProgress, TaskOutcome};
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of};

const STEP_WITH_A_QUICK_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["true"]
base_gate = false
"#;

fn step_with_the_gate(command: &str) -> String {
    format!(
        r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = [{command:?}]
base_gate = false
"#
    )
}

#[tokio::test]
async fn update_of_a_cancelled_turn_is_written_with_the_number_of_that_turn_and_moves_nothing() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "late-event");
    stage.write_workflow("feature", STEP_WITH_A_QUICK_CHECK);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "tool_call");

    soon(client.send_message(&task, "Stop and listen", MessageDelivery::Now))
        .await
        .unwrap();
    let events = stage.events_with_attention(1, "no_ready_signal");
    let shown_after_the_late_update = soon(client.show_task(&task)).await.unwrap();
    soon(client.signal_ready(&task)).await.unwrap();
    let events_of_the_closed_task = stage.events_with(1, "task_closed");

    let position_of = |kind_name: &str, turn: u64| {
        events
            .iter()
            .position(|event| {
                task_stage::name_of(event) == kind_name && event.occurrence.turn == Some(turn)
            })
            .unwrap_or_else(|| panic!("no `{kind_name}` of turn {turn}: {:#?}", names_of(&events)))
    };
    let messages_and_their_places: Vec<(String, Option<u64>, Option<&str>)> =
        events_named(&events, "agent_message")
            .into_iter()
            .map(|event| {
                (
                    stage.body_text(event),
                    event.occurrence.turn,
                    event.occurrence.step.as_deref(),
                )
            })
            .collect();
    assert_eq!(
        messages_and_their_places,
        [
            ("Working".to_owned(), Some(1), Some("implement")),
            ("Sent after the cancel".to_owned(), Some(1), None),
            ("Listening".to_owned(), Some(2), Some("implement")),
        ]
    );
    let late_update = events
        .iter()
        .position(|event| {
            event.occurrence.kind == EventKind::AgentMessage
                && stage.body_text(event) == "Sent after the cancel"
        })
        .unwrap();
    assert!(position_of("turn_stopped", 1) < late_update);
    assert!(late_update < position_of("turn_ended", 1));
    assert!(position_of("turn_ended", 1) < position_of("turn_started", 2));
    assert_eq!(events[late_update].occurrence.role, None);
    assert_eq!(events[late_update].occurrence.attempt, None);
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 2), "Stop and listen");
    assert_eq!(shown_after_the_late_update.last_turn, 2);
    assert_eq!(
        shown_after_the_late_update.steps[0].progress,
        StepProgress::Current
    );
    let [gate_started] = events_named(&events_of_the_closed_task, "gate_started")[..] else {
        panic!(
            "the gate ran once: {:#?}",
            names_of(&events_of_the_closed_task)
        );
    };
    assert_eq!(gate_started.occurrence.attempt, Some(1));
    assert_eq!(gate_started.occurrence.step.as_deref(), Some("implement"));
}

#[tokio::test]
async fn words_of_the_agent_after_its_turn_are_one_event_of_the_journal() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "words-after-the-turn");
    stage.write_workflow("feature", STEP_WITH_A_QUICK_CHECK);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;

    let events = stage.events_with(2, "agent_message");

    let messages: Vec<(String, Option<u64>, Option<&str>)> = events_named(&events, "agent_message")
        .into_iter()
        .map(|event| {
            (
                stage.body_text(event),
                event.occurrence.turn,
                event.occurrence.step.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        [
            (
                "Started a command in the background".to_owned(),
                Some(1),
                Some("implement")
            ),
            (
                "The background command has finished".to_owned(),
                Some(1),
                None
            ),
        ]
    );
}

#[tokio::test]
async fn result_of_a_stopped_gate_is_written_with_its_attempt_and_moves_nothing() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    let release_of_the_gate = stage.root().join("released.txt");
    let gate_that_waits = format!("test -f {} || sleep 300", release_of_the_gate.display());
    stage.write_workflow("feature", &step_with_the_gate(&gate_that_waits));
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "gate_started");

    soon(client.stop_task(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_finished");
    let shown_after_the_late_result = soon(client.show_task(&task)).await.unwrap();
    fs::write(release_of_the_gate, "released\n").unwrap();
    soon(client.signal_ready(&task)).await.unwrap();
    let events_of_the_closed_task = stage.events_with(1, "task_closed");

    let gate_cancelled = events
        .iter()
        .position(|event| event.occurrence.kind == EventKind::GateCancelled)
        .unwrap();
    assert_eq!(events[gate_cancelled].occurrence.attempt, Some(1));
    assert_eq!(
        events[gate_cancelled].occurrence.step.as_deref(),
        Some("implement")
    );
    let results_after_the_stop: Vec<(&EventKind, Option<u64>, Option<&str>)> = events
        [gate_cancelled + 1..]
        .iter()
        .map(|event| {
            (
                &event.occurrence.kind,
                event.occurrence.attempt,
                event.occurrence.step.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        results_after_the_stop,
        [
            (
                &EventKind::GateCommandFinished {
                    command: gate_that_waits.clone(),
                    exit_code: None,
                    timed_out: false,
                },
                Some(1),
                None
            ),
            (&EventKind::GateFinished { passed: false }, Some(1), None),
        ]
    );
    assert_eq!(shown_after_the_late_result.outcome, None);
    assert_eq!(
        shown_after_the_late_result.steps[0].progress,
        StepProgress::Current
    );
    let gate = shown_after_the_late_result.steps[0].gate.as_ref().unwrap();
    assert_eq!((gate.state, gate.attempt), (GateState::Cancelled, Some(1)));
    let attempts_of_the_started_gates: Vec<Option<u64>> =
        events_named(&events_of_the_closed_task, "gate_started")
            .into_iter()
            .map(|event| event.occurrence.attempt)
            .collect();
    assert_eq!(attempts_of_the_started_gates, [Some(1), Some(2)]);
    let [task_closed] = events_named(&events_of_the_closed_task, "task_closed")[..] else {
        panic!(
            "the task closed once: {:#?}",
            names_of(&events_of_the_closed_task)
        );
    };
    assert!(matches!(
        task_closed.occurrence.kind,
        EventKind::TaskClosed {
            outcome: TaskOutcome::Done,
            ..
        }
    ));
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 1);
}
