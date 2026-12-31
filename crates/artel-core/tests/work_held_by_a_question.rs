mod task_in_journal;

use artel_core::task::{Effect, TaskCommand, TaskCommandRefusal};
use artel_proto::{CheckKind, EventKind, MessageDelivery, StepLeave, TaskOutcome};
use task_in_journal::{TASK_NUMBER, TaskInJournal, kinds};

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
        task.ask_the_human_about_the_journal_of_the_project();
        assert!(task.holds_back_its_only_effect());
        task.accept_the_journal_of_the_project();
        assert!(!task.holds_back_its_only_effect());
        task.ask_the_human_about_the_processes_of_a_lost_agent();
        assert!(task.holds_back_its_only_effect());
        task.answer_about_the_processes_of_a_lost_agent();
        assert!(!task.holds_back_its_only_effect());
    }
}

#[test]
fn agent_that_lost_its_keeper_in_a_turn_is_started_again_only_after_the_answer() {
    let mut task = task_on_its_last_step();
    let turn = task.start_the_due_turn();
    task.ask_the_human_about_the_processes_of_a_lost_agent();

    task.interrupt_turn(turn, "the keeper of the agent was killed");
    let waits_before_the_answer = task.holds_back_its_only_effect();
    task.answer_about_the_processes_of_a_lost_agent();

    assert!(waits_before_the_answer);
    assert!(!task.holds_back_its_only_effect());
    assert!(matches!(task.only_effect(), Effect::OpenSession(_)));
}

#[test]
fn task_closes_by_its_green_gate_before_the_answer_about_the_processes() {
    let mut task = task_on_its_last_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.ask_the_human_about_the_processes_of_a_lost_agent();

    task.finish_the_gate(true);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert_eq!(task.only_effect(), Effect::FoldCopy);
    assert!(!task.holds_back_its_only_effect());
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

fn task_whose_closing_waits_for_the_answer_about_the_journal() -> TaskInJournal {
    let mut task = task_on_its_last_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.ask_the_human_about_the_journal_of_the_project();
    task.finish_the_gate(true);
    task
}

#[test]
fn green_gate_of_the_last_step_closes_the_task_only_after_the_journal_is_accepted() {
    let mut task = task_whose_closing_waits_for_the_answer_about_the_journal();
    let events_of_the_restart = task.restart_the_daemon();
    let outcome_before_the_answer = task.state().outcome();

    let events_after_the_answer = task.accept_the_journal_of_the_project();

    assert_eq!(
        kinds(&events_of_the_restart),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(outcome_before_the_answer, None);
    assert_eq!(
        kinds(&events_after_the_answer)[0],
        EventKind::StepPassed,
        "{events_after_the_answer:#?}"
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn task_whose_last_step_is_passed_already_closes_only_after_the_journal_is_accepted() {
    let mut task = task_whose_closing_waits_for_the_answer_about_the_journal();
    let events_of_the_passed_step = task.let_happen(EventKind::StepPassed);
    let events_of_the_restart = task.restart_the_daemon();
    let outcome_before_the_answer = task.state().outcome();

    task.accept_the_journal_of_the_project();

    assert_eq!(kinds(&events_of_the_passed_step), [EventKind::StepPassed]);
    assert_eq!(
        kinds(&events_of_the_restart),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(outcome_before_the_answer, None);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn human_abandons_a_task_whose_closing_waits_for_the_answer_about_the_journal() {
    let mut before_the_last_step_is_passed =
        task_whose_closing_waits_for_the_answer_about_the_journal();
    let mut after_the_last_step_is_passed =
        task_whose_closing_waits_for_the_answer_about_the_journal();
    after_the_last_step_is_passed.let_happen(EventKind::StepPassed);

    for task in [
        &mut before_the_last_step_is_passed,
        &mut after_the_last_step_is_passed,
    ] {
        task.handle(TaskCommand::Abandon);

        assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
        assert_eq!(task.only_effect(), Effect::FoldCopy);
        assert!(!task.holds_back_its_only_effect());
        assert_eq!(
            task.try_handle(TaskCommand::Abandon),
            Err(TaskCommandRefusal::TaskClosed { task: TASK_NUMBER })
        );
    }
}

#[test]
fn copy_of_a_task_closed_by_an_unverified_line_is_folded_only_after_the_journal_is_accepted() {
    let mut task = task_on_its_last_step();
    task.handle(TaskCommand::Abandon);
    task.ask_the_human_about_the_journal_of_the_project();
    task.restart_the_daemon();

    assert_eq!(task.only_effect(), Effect::FoldCopy);
    assert!(task.holds_back_its_only_effect());
    task.accept_the_journal_of_the_project();
    assert_eq!(task.only_effect(), Effect::FoldCopy);
    assert!(!task.holds_back_its_only_effect());
}

#[test]
fn human_returns_to_an_earlier_step_before_the_journal_is_accepted() {
    let mut task = task_whose_closing_waits_for_the_answer_about_the_journal();

    task.handle(TaskCommand::LeaveStep(StepLeave::Return {
        to: "plan".to_owned(),
        remark: None,
    }));

    assert_eq!(
        task.state().current_step().map(|step| step.id.as_str()),
        Some("plan")
    );
    assert!(task.holds_back_its_only_effect());
}

#[test]
fn message_sent_while_the_closing_waited_is_read_after_the_journal_is_accepted() {
    let mut task = task_whose_closing_waits_for_the_answer_about_the_journal();
    task.queue_message(MessageDelivery::AfterTurn, "Добавь пример в README.");

    let events_after_the_answer = task.accept_the_journal_of_the_project();
    let prompt = task.due_prompt();

    assert_eq!(kinds(&events_after_the_answer), []);
    assert_eq!(prompt.messages.len(), 1);
    assert_eq!(task.state().outcome(), None);
}

#[test]
fn skip_of_the_last_step_closes_the_task_only_after_the_journal_is_accepted() {
    let mut task = task_on_its_last_step();
    task.ask_the_human_about_the_journal_of_the_project();

    task.handle(TaskCommand::LeaveStep(StepLeave::Skip));
    let outcome_before_the_answer = task.state().outcome();
    task.accept_the_journal_of_the_project();

    assert_eq!(outcome_before_the_answer, None);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}
