mod task_in_journal;

use artel_core::task::{Effect, TaskCommand};
use artel_proto::{CheckKind, EventKind, MessageDelivery, TaskOutcome};
use task_in_journal::{TaskInJournal, kinds};

const PLAN_AND_IMPLEMENT: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
"#;

const IMPLEMENT_WITH_A_QUICK_CHECK: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
quick = ["make lint"]
"#;

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_on_its_last_step() -> TaskInJournal {
    let mut task = task_before_its_first_turn(PLAN_AND_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

#[test]
fn task_starts_neither_its_copy_nor_a_turn_nor_a_gate_until_the_answer() {
    let mut without_a_copy = TaskInJournal::created_from(PLAN_AND_IMPLEMENT);
    let mut before_a_turn = task_on_its_last_step();
    let mut before_a_gate = task_on_its_last_step();
    before_a_gate.run_a_turn_with_the_ready_signal_of_the_agent();
    assert!(matches!(without_a_copy.only_effect(), Effect::PrepareCopy));
    assert!(matches!(
        before_a_turn.only_effect(),
        Effect::StartTurn { .. }
    ));
    assert!(matches!(
        before_a_gate.only_effect(),
        Effect::RunGate { .. }
    ));

    for task in [&mut without_a_copy, &mut before_a_turn, &mut before_a_gate] {
        assert!(!task.holds_back_its_only_effect());
        task.ask_the_human_about_the_files_of_the_project();
        assert!(task.holds_back_its_only_effect());
        task.answer_about_the_files_of_the_project();
        assert!(!task.holds_back_its_only_effect());
    }
}

#[test]
fn running_turn_can_be_stopped_by_the_human_before_the_answer() {
    let mut task = task_on_its_last_step();
    let turn = task.start_the_due_turn();
    task.ask_the_human_about_the_files_of_the_project();

    task.handle(TaskCommand::Stop);

    assert_eq!(task.only_effect(), Effect::CancelTurn { turn });
    assert!(!task.holds_back_its_only_effect());
}

#[test]
fn green_gate_of_the_last_step_closes_the_task_and_its_copy_is_folded_before_the_answer() {
    let mut task = task_on_its_last_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.ask_the_human_about_the_files_of_the_project();

    task.finish_the_gate(true);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert_eq!(task.only_effect(), Effect::FoldCopy);
    assert!(!task.holds_back_its_only_effect());
}

#[test]
fn message_for_now_ends_the_running_quick_check_only_after_the_answer() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_QUICK_CHECK);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    let quick_check = task.only_effect();
    task.ask_the_human_about_the_files_of_the_project();

    task.queue_message(MessageDelivery::Now, "Останься на этом шаге.");
    let effect_before_the_answer = task.only_effect();
    let events_after_the_answer = task.answer_about_the_files_of_the_project();

    assert!(matches!(quick_check, Effect::RunQuickCheck { .. }));
    assert_eq!(effect_before_the_answer, quick_check);
    assert_eq!(
        kinds(&events_after_the_answer),
        [EventKind::CheckCancelled {
            check: CheckKind::Quick
        }]
    );
}

#[test]
fn message_for_now_stops_the_running_turn_only_after_the_answer() {
    let mut task = task_on_its_last_step();
    let turn = task.start_the_due_turn();
    task.ask_the_human_about_the_files_of_the_project();

    let events_of_the_message = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::Now,
        },
        "Не трогай схему журнала.",
    );
    let effects_before_the_answer = task.effects();
    let events_after_the_answer = task.answer_about_the_files_of_the_project();

    assert_eq!(
        kinds(&events_of_the_message),
        [EventKind::MessageQueued {
            delivery: MessageDelivery::Now
        }]
    );
    assert_eq!(effects_before_the_answer, []);
    assert_eq!(kinds(&events_after_the_answer), [EventKind::TurnStopped]);
    assert_eq!(task.only_effect(), Effect::CancelTurn { turn });
}
