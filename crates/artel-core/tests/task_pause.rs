mod task_in_journal;

use artel_core::task::{Effect, HarnessNote, TaskCommand, TaskCommandRefusal};
use artel_proto::{Event, EventKind, MessageDelivery, StepLeave, TaskOutcome};
use task_in_journal::{SECONDS_BETWEEN_EVENTS, TASK_NUMBER, TaskInJournal, kinds};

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
max_attempts = 1
"#;

const GATE_BEFORE_THE_LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const APPROVED_STEP: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
"#;

const PAUSED_ALREADY: TaskCommandRefusal =
    TaskCommandRefusal::TaskIsPausedAlready { task: TASK_NUMBER };
const NOT_PAUSED: TaskCommandRefusal = TaskCommandRefusal::TaskIsNotPaused { task: TASK_NUMBER };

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

fn task_paused_after_the_green_gate_of_its_last_step() -> TaskInJournal {
    let mut task = task_on_its_last_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::Pause);
    task.finish_the_gate(true);
    task
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

fn holds_back_its_only_effect(task: &TaskInJournal) -> bool {
    task.state().holds_back(&task.only_effect())
}

fn outcome_and_wait_for_the_human(events: &[Event]) -> (TaskOutcome, u64) {
    let Some(EventKind::TaskClosed {
        outcome,
        human_wait_milliseconds,
        ..
    }) = kinds(events).pop()
    else {
        panic!("the task is not closed: {events:?}");
    };
    (outcome, human_wait_milliseconds)
}

#[test]
fn paused_task_holds_back_a_new_turn_and_still_stops_a_running_one() {
    let mut task = task_on_its_last_step();
    let holds_back_before_the_pause = holds_back_its_only_effect(&task);
    task.handle(TaskCommand::Pause);
    let holds_back_the_new_turn = holds_back_its_only_effect(&task);
    task.handle(TaskCommand::Resume);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::Pause);
    task.handle(TaskCommand::Stop);

    assert!(!holds_back_before_the_pause);
    assert!(holds_back_the_new_turn);
    assert_eq!(task.only_effect(), Effect::CancelTurn { turn });
    assert!(!holds_back_its_only_effect(&task));
}

#[test]
fn green_gate_moves_a_paused_task_to_the_next_step_whose_turn_waits() {
    let mut task = task_before_its_first_turn(GATE_BEFORE_THE_LAST_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::Pause);

    let events = task.finish_the_gate(true);

    assert_eq!(
        kinds(&events),
        [
            EventKind::GateFinished { passed: true },
            EventKind::StepPassed,
            EventKind::StepEntered,
        ]
    );
    assert_eq!(current_step_of(&task), Some("polish"));
    assert!(task.state().is_paused());
    assert!(matches!(task.only_effect(), Effect::StartTurn { .. }));
    assert!(holds_back_its_only_effect(&task));

    task.handle(TaskCommand::Resume);

    assert!(!holds_back_its_only_effect(&task));
}

#[test]
fn green_gate_of_the_last_step_closes_a_paused_task_only_after_the_pause() {
    let mut task = task_on_its_last_step();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::Pause);

    let events_on_pause = task.finish_the_gate(true);
    let events_of_the_restart = task.restart_the_daemon();
    let step_on_pause = current_step_of(&task).map(str::to_owned);
    let outcome_on_pause = task.state().outcome();
    let events_after_the_pause = task.handle(TaskCommand::Resume);

    assert_eq!(
        kinds(&events_on_pause),
        [EventKind::GateFinished { passed: true }]
    );
    assert_eq!(
        kinds(&events_of_the_restart),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(step_on_pause.as_deref(), Some("implement"));
    assert_eq!(outcome_on_pause, None);
    assert_eq!(
        kinds(&events_after_the_pause)[..2],
        [EventKind::TaskResumed, EventKind::StepPassed]
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn paused_task_whose_last_step_is_over_can_still_return_to_an_earlier_step() {
    let mut task = task_paused_after_the_green_gate_of_its_last_step();

    let events = task.handle(TaskCommand::LeaveStep(StepLeave::Return {
        to: "plan".to_owned(),
        remark: None,
    }));

    assert_eq!(
        kinds(&events)[1..],
        [
            EventKind::StepReturned {
                to: "plan".to_owned()
            },
            EventKind::StepEntered,
        ]
    );
    assert_eq!(current_step_of(&task), Some("plan"));
    assert!(holds_back_its_only_effect(&task));
}

#[test]
fn message_sent_after_the_last_gate_on_pause_is_read_before_the_task_closes() {
    let mut task = task_paused_after_the_green_gate_of_its_last_step();
    task.queue_message(MessageDelivery::AfterTurn, "Добавь пример в README.");

    let events = task.handle(TaskCommand::Resume);
    let prompt = task.due_prompt();
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(kinds(&events), [EventKind::TaskResumed]);
    assert_eq!(prompt.messages.len(), 1);
    assert!(prompt.notes.contains(&HarnessNote::ReadySignalDropped));
    assert_eq!(
        task.only_effect(),
        Effect::RunGate {
            step: "implement".to_owned(),
            attempt: 2,
            commands: vec!["make test".to_owned()],
        }
    );
}

#[test]
fn message_removed_before_the_end_of_the_pause_does_not_keep_the_task_open() {
    let mut task = task_paused_after_the_green_gate_of_its_last_step();
    let message = task.queue_message(MessageDelivery::AfterTurn, "Добавь пример в README.");
    task.handle(TaskCommand::RemoveMessage { message });

    task.handle(TaskCommand::Resume);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn message_for_now_stops_the_running_turn_only_after_the_pause() {
    let mut task = task_on_its_last_step();
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::Pause);

    let events_of_the_message = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::Now,
        },
        "Не трогай схему журнала.",
    );
    let effects_on_pause = task.effects();
    let events_after_the_pause = task.handle(TaskCommand::Resume);

    assert_eq!(
        kinds(&events_of_the_message),
        [EventKind::MessageQueued {
            delivery: MessageDelivery::Now
        }]
    );
    assert_eq!(effects_on_pause, []);
    assert_eq!(
        kinds(&events_after_the_pause),
        [EventKind::TaskResumed, EventKind::TurnStopped]
    );
    assert_eq!(task.only_effect(), Effect::CancelTurn { turn });
}

#[test]
fn step_skipped_on_pause_gives_way_to_the_next_one_whose_turn_waits() {
    let mut task = task_before_its_first_turn(PLAN_AND_IMPLEMENT);
    task.handle(TaskCommand::Pause);

    let events = task.handle(TaskCommand::LeaveStep(StepLeave::Skip));

    assert_eq!(
        kinds(&events)[1..],
        [
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered
        ]
    );
    assert_eq!(current_step_of(&task), Some("implement"));
    assert!(task.state().is_paused());
    assert!(!task.state().skips_its_last_step_after_the_pause());
    assert!(holds_back_its_only_effect(&task));
}

#[test]
fn last_step_skipped_on_pause_closes_the_task_only_after_the_pause() {
    let mut task = task_on_its_last_step();
    task.handle(TaskCommand::Pause);

    let skip_waits_before_it_is_asked = task.state().skips_its_last_step_after_the_pause();
    let events_of_the_skip = task.handle(TaskCommand::LeaveStep(StepLeave::Skip));
    let skip_waits_on_pause = task.state().skips_its_last_step_after_the_pause();
    let outcome_on_pause = task.state().outcome();
    let events_after_the_pause = task.handle(TaskCommand::Resume);

    assert_eq!(
        kinds(&events_of_the_skip),
        [EventKind::StepLeaveRequested(StepLeave::Skip)]
    );
    assert_eq!(outcome_on_pause, None);
    assert_eq!(
        (skip_waits_before_it_is_asked, skip_waits_on_pause),
        (false, true)
    );
    assert_eq!(
        kinds(&events_after_the_pause)[..2],
        [
            EventKind::TaskResumed,
            EventKind::StepSkipped {
                unmet_condition: None
            }
        ]
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert!(!task.state().skips_its_last_step_after_the_pause());
}

#[test]
fn skip_of_the_last_step_waits_for_the_pause_while_its_running_turn_is_stopped() {
    let mut task = task_on_its_last_step();
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::Pause);

    task.handle(TaskCommand::LeaveStep(StepLeave::Skip));
    let skip_waits_while_the_turn_is_stopped = task.state().skips_its_last_step_after_the_pause();
    task.end_turn(turn);

    assert!(skip_waits_while_the_turn_is_stopped);
    assert!(task.state().skips_its_last_step_after_the_pause());
    assert_eq!(task.state().outcome(), None);
}

#[test]
fn return_asked_on_pause_is_not_taken_for_a_skip() {
    let mut task = task_on_its_last_step();
    task.start_the_due_turn();
    task.handle(TaskCommand::Pause);

    task.handle(TaskCommand::LeaveStep(StepLeave::Return {
        to: "plan".to_owned(),
        remark: None,
    }));

    assert!(!task.state().skips_its_last_step_after_the_pause());
}

#[test]
fn abandon_closes_a_paused_task_at_once_and_its_copy_is_folded() {
    let mut task = task_on_its_last_step();
    task.handle(TaskCommand::Pause);

    let events = task.handle(TaskCommand::Abandon);

    assert_eq!(
        outcome_and_wait_for_the_human(&events),
        (TaskOutcome::Abandoned, 0)
    );
    assert!(!task.state().is_paused());
    assert_eq!(task.only_effect(), Effect::FoldCopy);
    assert!(!holds_back_its_only_effect(&task));
}

#[test]
fn second_pause_and_needless_resume_are_refused() {
    let mut task = task_on_its_last_step();

    let resume_before_any_pause = task.try_handle(TaskCommand::Resume);
    task.handle(TaskCommand::Pause);
    let second_pause = task.try_handle(TaskCommand::Pause);
    task.handle(TaskCommand::Resume);
    let second_resume = task.try_handle(TaskCommand::Resume);
    task.handle(TaskCommand::Abandon);
    let pause_of_a_closed_task = task.try_handle(TaskCommand::Pause);
    let resume_of_a_closed_task = task.try_handle(TaskCommand::Resume);

    let task_closed = TaskCommandRefusal::TaskClosed { task: TASK_NUMBER };
    assert_eq!(resume_before_any_pause.unwrap_err(), NOT_PAUSED);
    assert_eq!(second_pause.unwrap_err(), PAUSED_ALREADY);
    assert_eq!(second_resume.unwrap_err(), NOT_PAUSED);
    assert_eq!(pause_of_a_closed_task.unwrap_err(), task_closed);
    assert_eq!(resume_of_a_closed_task.unwrap_err(), task_closed);
}

#[test]
fn time_on_pause_is_not_counted_as_waiting_for_the_human() {
    let seconds_on_pause = 600;
    let mut task = task_before_its_first_turn(APPROVED_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::Pause);
    task.let_time_pass(seconds_on_pause);
    task.handle(TaskCommand::Resume);

    let events = task.handle(TaskCommand::ApproveStep);

    let seconds_before_the_pause = SECONDS_BETWEEN_EVENTS;
    let seconds_after_the_pause = SECONDS_BETWEEN_EVENTS;
    let seconds_of_waiting = seconds_before_the_pause + seconds_after_the_pause;
    assert_eq!(
        outcome_and_wait_for_the_human(&events),
        (
            TaskOutcome::Done,
            u64::try_from(seconds_of_waiting * 1_000).unwrap()
        )
    );
}
