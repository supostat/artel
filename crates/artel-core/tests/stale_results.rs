mod task_in_journal;

use artel_core::task::{Effect, ReadySignal, TaskCommand};
use artel_proto::{EventKind, Occurrence, SignalSource, TaskOutcome};
use task_in_journal::{
    PLAIN_INTERRUPTION, TASK_NUMBER, TaskInJournal, kinds, plain_interruption_of,
};

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
"#;

fn task_before_its_first_turn() -> TaskInJournal {
    let mut task = TaskInJournal::created_from(IMPLEMENT_WITH_A_GATE);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_in_its_second_turn() -> TaskInJournal {
    let mut task = task_before_its_first_turn();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    task.start_the_due_turn();
    task
}

fn task_in_its_second_gate_attempt() -> TaskInJournal {
    let mut task = task_in_its_second_turn();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn: 2 }));
    task.end_turn(2);
    task
}

#[test]
fn end_of_a_past_turn_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_turn();
    let state_before = task.state().clone();

    let events = task.end_turn(1);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(events[0].occurrence.task, Some(TASK_NUMBER));
    assert_eq!(events[0].occurrence.turn, Some(1));
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(task.events().last(), Some(&events[0]));
    assert_eq!(task.state(), &state_before);
}

#[test]
fn end_of_the_current_turn_still_counts_after_a_stale_one() {
    let mut task = task_in_its_second_turn();
    task.end_turn(1);

    let events = task.end_turn(2);

    assert_eq!(events[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(events[0].occurrence.duration_milliseconds, Some(20_000));
    assert_eq!(task.state().last_turn(), 2);
    assert_eq!(task.effects(), []);
}

#[test]
fn interruption_of_a_past_turn_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_turn();
    let state_before = task.state().clone();

    let events = task.handle(plain_interruption_of(1));

    assert_eq!(kinds(&events), [PLAIN_INTERRUPTION]);
    assert_eq!(task.state(), &state_before);
}

#[test]
fn ready_signal_of_a_past_turn_is_recorded_and_starts_no_gate() {
    let mut task = task_in_its_second_turn();
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn: 1 }));
    let state_after_the_signal = task.state().clone();
    task.end_turn(2);

    assert_eq!(
        kinds(&events),
        [EventKind::ReadySignalled {
            source: SignalSource::Agent
        }]
    );
    assert_eq!(events[0].occurrence.turn, Some(1));
    assert_eq!(state_after_the_signal, state_before);
    assert_eq!(task.effects(), []);
}

#[test]
fn start_of_a_turn_with_another_number_is_recorded_and_changes_nothing() {
    let mut task = task_before_its_first_turn();
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::RecordTurnStarted { turn: 5 });

    assert_eq!(kinds(&events), [EventKind::TurnStarted]);
    assert_eq!(events[0].occurrence.turn, Some(5));
    assert_eq!(task.state(), &state_before);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 1, .. }
    ));
}

#[test]
fn result_of_a_past_gate_attempt_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_gate_attempt();
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::RecordGateFinished {
        attempt: 1,
        passed: true,
    });

    assert_eq!(kinds(&events), [EventKind::GateFinished { passed: true }]);
    assert_eq!(events[0].occurrence.attempt, Some(1));
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(task.state(), &state_before);
    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 2, .. }
    ));
}

#[test]
fn failed_command_of_a_past_gate_attempt_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_gate_attempt();
    let state_before = task.state().clone();

    let events = task.handle_with_output(
        TaskCommand::RecordGateCommand {
            attempt: 1,
            command: "cargo test".to_owned(),
            exit_code: Some(101),
            timed_out: false,
            duration_milliseconds: 700,
        },
        "late output of the cancelled gate",
    );

    assert_eq!(events[0].occurrence.attempt, Some(1));
    assert!(events[0].body.is_some());
    assert_eq!(task.state(), &state_before);
}

#[test]
fn gate_result_written_without_a_step_never_moves_the_gate_with_the_same_attempt_number() {
    let mut task = task_in_its_second_gate_attempt();
    let state_before = task.state().clone();
    let results_of_a_gate_of_an_earlier_visit = [
        EventKind::GateCommandFinished {
            command: "cargo test".to_owned(),
            exit_code: Some(101),
            timed_out: false,
        },
        EventKind::GateFinished { passed: true },
        EventKind::GateCancelled,
    ];

    for result in results_of_a_gate_of_an_earlier_visit {
        let moment = task.next_moment();
        task.append_without_applying(Occurrence {
            task: Some(TASK_NUMBER),
            attempt: Some(2),
            ..Occurrence::new(moment, result)
        });
    }

    assert_eq!(task.folded_from_the_journal(), state_before);
}

#[test]
fn gate_result_during_a_turn_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_turn();
    let state_before = task.state().clone();

    task.handle(TaskCommand::RecordGateFinished {
        attempt: 2,
        passed: true,
    });

    assert_eq!(task.state(), &state_before);
}

#[test]
fn result_that_comes_after_the_task_closed_is_recorded_and_changes_nothing() {
    let mut task = task_in_its_second_gate_attempt();
    task.finish_the_gate(true);
    let state_before = task.state().clone();

    let events = task.end_turn(2);

    assert_eq!(events.len(), 1);
    assert_eq!(task.state(), &state_before);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}
