mod task_in_journal;

use artel_core::attention::AttentionMatter;
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_proto::{AttentionReason, EventKind, MessageDelivery, StepMode, TaskOutcome};
use task_in_journal::{TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds};

const DIALOG_PLAN: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
mode = "dialog"
approve = true
"#;

const DIALOG_IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
mode = "dialog"
gate = ["cargo test"]
base_gate = false
"#;

const IMPLEMENT_WITH_TWO_ATTEMPTS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
max_attempts = 2
"#;

const NOTE_THEN_SUMMARY: &str = r#"
name = "feature"

[[step]]
id = "note"
instruction = "Запиши находки."

[[step]]
id = "summary"
instruction = "Подведи итог."
"#;

const IMPLEMENT_THEN_REVIEW_BY_ANOTHER_ROLE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "review"
role = "review"
instruction = "Проверь."
"#;

const REMINDER: &str = "The turn ended without a ready signal. If the step is done, call \
                        `step_done`. If you cannot go on, call `blocked` with the reason. \
                        Otherwise continue the step.";

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_with_connected_tools(template: &str) -> TaskInJournal {
    let mut task = task_before_its_first_turn(template);
    task.connect_tools();
    task
}

fn task_after_a_turn_without_a_signal(template: &str) -> TaskInJournal {
    let mut task = task_with_connected_tools(template);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    task
}

fn dialog_task_after_a_quiet_turn() -> TaskInJournal {
    let mut task = task_with_connected_tools(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Давай обсудим формат курсора.");
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    task
}

fn task_with_a_running_gate() -> TaskInJournal {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn switch_to(task: &mut TaskInJournal, mode: StepMode) -> Vec<EventKind> {
    kinds(&task.handle(TaskCommand::SwitchMode { mode }))
}

#[test]
fn dialog_step_waits_for_a_message_of_the_human() {
    let task = task_before_its_first_turn(DIALOG_PLAN);

    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.state().current_mode(), Some(StepMode::Dialog));
}

#[test]
fn first_message_in_a_dialog_step_carries_the_instruction_of_the_step() {
    let mut task = task_before_its_first_turn(DIALOG_PLAN);

    task.queue_message(MessageDelivery::AfterTurn, "Давай обсудим формат курсора.");

    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [HarnessNote::Instruction {
            task_title: TASK_TITLE.to_owned(),
            instruction: "Составь план.".to_owned(),
        }]
    );
    assert_eq!(
        task.render(&prompt),
        "Task: Подписка с курсором\n\nСоставь план.\n\nДавай обсудим формат курсора."
    );
}

#[test]
fn dialog_turn_without_a_ready_signal_ends_quietly() {
    let mut task = task_with_connected_tools(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Давай обсудим формат курсора.");
    let turn = task.start_the_due_turn();

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn red_gate_of_a_dialog_step_waits_for_the_human() {
    let mut task = task_before_its_first_turn(DIALOG_IMPLEMENT_WITH_A_GATE);
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    let effects_after_the_red_gate = task.effects();
    task.queue_message(MessageDelivery::AfterTurn, "Посмотри тест на обрыв.");

    assert_eq!(kinds(&events), [EventKind::GateFinished { passed: false }]);
    assert_eq!(effects_after_the_red_gate, []);
    let prompt = task.due_prompt();
    assert!(matches!(
        prompt.notes[..],
        [HarnessNote::GateFailure { attempt: 1, .. }]
    ));
    assert!(
        task.render(&prompt)
            .ends_with("\n\nПосмотри тест на обрыв."),
        "{}",
        task.render(&prompt)
    );
}

#[test]
fn agent_that_never_saw_the_instruction_gets_it_before_the_news_of_the_red_gate() {
    let mut task = task_before_its_first_turn(DIALOG_IMPLEMENT_WITH_A_GATE);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");

    task.queue_message(MessageDelivery::AfterTurn, "Почини тест на обрыв.");

    let prompt = task.due_prompt();
    assert!(matches!(
        prompt.notes[..],
        [
            HarnessNote::Instruction { .. },
            HarnessNote::GateFailure { attempt: 1, .. }
        ]
    ));
    assert!(
        task.render(&prompt)
            .starts_with("Task: Подписка с курсором\n\nРеализуй.\n\nGate attempt 1 failed"),
        "{}",
        task.render(&prompt)
    );
}

#[test]
fn rework_of_a_dialog_step_waits_for_the_human() {
    let mut task = task_before_its_first_turn(DIALOG_PLAN);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    task.handle(TaskCommand::RejectStep);
    let effects_after_the_rejection = task.effects();
    task.queue_message(MessageDelivery::AfterTurn, "Перепиши раздел про откат.");

    assert_eq!(effects_after_the_rejection, []);
    assert!(matches!(
        task.due_prompt().notes[..],
        [HarnessNote::Rework { .. }, HarnessNote::Instruction { .. }]
    ));
}

#[test]
fn auto_turn_without_a_ready_signal_gets_one_reminder() {
    let mut task = task_with_connected_tools(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.state().attention_items(), []);
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [HarnessNote::Reminder]);
    assert_eq!(task.render(&prompt), REMINDER);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn second_turn_without_a_ready_signal_becomes_an_item_of_the_queue() {
    let mut task = task_after_a_turn_without_a_signal(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let reminder_turn = task.start_the_due_turn();

    let events = task.end_turn(reminder_turn);

    assert_eq!(
        kinds(&events)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::NoReadySignal
        }
    );
    assert_eq!(
        task.only_attention_item().matter,
        AttentionMatter::NoReadySignal
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn agent_without_connected_tools_is_not_reminded() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();

    let events = task.end_turn(turn);

    assert_eq!(
        kinds(&events)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::NoReadySignal
        }
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn session_kept_for_a_step_of_another_role_keeps_its_connected_tools() {
    let mut task = task_with_connected_tools(IMPLEMENT_THEN_REVIEW_BY_ANOTHER_ROLE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.open_session_for("review", "claude");
    let turn_of_the_review = task.start_the_due_turn();

    task.end_turn(turn_of_the_review);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.due_prompt().notes, [HarnessNote::Reminder]);
}

#[test]
fn session_of_another_agent_starts_without_connected_tools() {
    let mut task = task_with_connected_tools(IMPLEMENT_THEN_REVIEW_BY_ANOTHER_ROLE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.open_session_for("review", "codex");
    let turn_of_the_review = task.start_the_due_turn();

    let events = task.end_turn(turn_of_the_review);

    assert_eq!(
        kinds(&events)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::NoReadySignal
        }
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn reminder_is_due_again_after_a_ready_signal() {
    let mut task = task_after_a_turn_without_a_signal(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    let turn_about_the_gate = task.start_the_due_turn();

    task.end_turn(turn_about_the_gate);

    assert_eq!(task.due_prompt().notes, [HarnessNote::Reminder]);
}

#[test]
fn switching_a_dialog_step_to_auto_starts_the_turn_it_held_back() {
    let mut task = task_before_its_first_turn(DIALOG_PLAN);

    let events = switch_to(&mut task, StepMode::Auto);

    assert_eq!(
        events,
        [EventKind::ModeSwitched {
            mode: StepMode::Auto
        }]
    );
    assert_eq!(task.state().current_mode(), Some(StepMode::Auto));
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 1, .. }
    ));
    assert!(matches!(
        task.due_prompt().notes[..],
        [HarnessNote::Instruction { .. }]
    ));
}

#[test]
fn switching_to_dialog_closes_the_item_about_the_missing_signal() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();
    let ended = task.end_turn(turn);

    let events = switch_to(&mut task, StepMode::Dialog);

    assert_eq!(
        events,
        [
            EventKind::ModeSwitched {
                mode: StepMode::Dialog
            },
            EventKind::AttentionResolved {
                raised: ended[1].sequence_number,
                choice: None,
                text: None,
            },
        ]
    );
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.effects(), []);
}

#[test]
fn switching_to_dialog_withdraws_the_reminder_that_was_not_sent() {
    let mut task = task_after_a_turn_without_a_signal(IMPLEMENT_WITH_TWO_ATTEMPTS);

    switch_to(&mut task, StepMode::Dialog);
    let effects_in_dialog = task.effects();
    switch_to(&mut task, StepMode::Auto);

    assert_eq!(effects_in_dialog, []);
    assert_eq!(task.due_prompt().notes, [HarnessNote::Reminder]);
}

#[test]
fn switching_to_auto_after_a_quiet_dialog_turn_reminds_the_agent() {
    let mut task = dialog_task_after_a_quiet_turn();

    let events = switch_to(&mut task, StepMode::Auto);

    assert_eq!(
        events,
        [EventKind::ModeSwitched {
            mode: StepMode::Auto
        }]
    );
    assert_eq!(task.due_prompt().notes, [HarnessNote::Reminder]);
}

#[test]
fn switching_during_a_turn_leaves_the_turn_running() {
    let mut task = task_with_connected_tools(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();

    switch_to(&mut task, StepMode::Dialog);
    let effects_during_the_turn = task.effects();
    let ended = task.end_turn(turn);

    assert_eq!(effects_during_the_turn, []);
    assert!(matches!(kinds(&ended)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.effects(), []);
}

#[test]
fn switching_keeps_the_session_of_the_step() {
    let mut task = dialog_task_after_a_quiet_turn();

    switch_to(&mut task, StepMode::Auto);
    switch_to(&mut task, StepMode::Dialog);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжим.");

    assert!(
        matches!(task.only_effect(), Effect::StartTurn { turn: 2, .. }),
        "{:?}",
        task.effects()
    );
}

#[test]
fn next_step_starts_in_the_mode_of_its_template() {
    let mut task = task_before_its_first_turn(NOTE_THEN_SUMMARY);
    switch_to(&mut task, StepMode::Dialog);

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(task.state().current_step().unwrap().id, "summary");
    assert_eq!(task.state().current_mode(), Some(StepMode::Auto));
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 1, .. }
    ));
}

#[test]
fn stop_cancels_the_running_turn_and_keeps_the_step() {
    let mut task = task_with_connected_tools(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();

    let stopped = task.handle(TaskCommand::Stop);
    let effects_after_the_stop = task.effects();
    let ended = task.end_turn(turn);

    assert_eq!(kinds(&stopped), [EventKind::TurnStopped]);
    assert_eq!(stopped[0].occurrence.turn, Some(turn));
    assert_eq!(stopped[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(effects_after_the_stop, [Effect::CancelTurn { turn }]);
    assert!(matches!(kinds(&ended)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.state().current_step().unwrap().id, "implement");
    assert_eq!(task.state().attempt(), Some(1));
}

#[test]
fn stopped_turn_is_continued_by_a_message_of_the_human() {
    let mut task = task_with_connected_tools(IMPLEMENT_WITH_TWO_ATTEMPTS);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::Stop);
    task.end_turn(turn);

    task.queue_message(MessageDelivery::AfterTurn, "Сначала тест, потом код.");

    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, []);
    assert_eq!(task.render(&prompt), "Сначала тест, потом код.");
}

#[test]
fn stop_cancels_the_running_gate_and_keeps_the_step() {
    let mut task = task_with_a_running_gate();

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(kinds(&events), [EventKind::GateCancelled]);
    assert_eq!(events[0].occurrence.attempt, Some(1));
    assert_eq!(events[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.state().current_step().unwrap().id, "implement");
}

#[test]
fn cancelled_gate_does_not_spend_an_attempt_of_the_step() {
    let mut task = task_with_a_running_gate();
    task.handle(TaskCommand::Stop);

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    let gate_after_the_cancelled_one = task.only_effect();
    let first_red_gate = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let second_red_gate = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");

    assert!(matches!(
        gate_after_the_cancelled_one,
        Effect::RunGate { attempt: 2, .. }
    ));
    assert_eq!(
        kinds(&first_red_gate),
        [EventKind::GateFinished { passed: false }]
    );
    assert_eq!(
        kinds(&second_red_gate)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::AttemptCeiling
        }
    );
}

#[test]
fn result_of_a_cancelled_gate_is_recorded_and_changes_nothing() {
    let mut task = task_with_a_running_gate();
    task.handle(TaskCommand::Stop);
    let state_after_the_stop = task.state().clone();

    let events = task.handle(TaskCommand::RecordGateFinished {
        attempt: 1,
        passed: true,
    });

    assert_eq!(kinds(&events), [EventKind::GateFinished { passed: true }]);
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(task.state(), &state_after_the_stop);
}

#[test]
fn there_is_nothing_to_stop_between_a_turn_and_a_gate() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);

    let refusal = task.try_handle(TaskCommand::Stop).unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NothingToStop { task: TASK_NUMBER }
    );
}

#[test]
fn abandon_closes_the_task_in_the_middle_of_a_turn() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.start_the_due_turn();

    let events = task.handle(TaskCommand::Abandon);

    assert_eq!(
        kinds(&events),
        [EventKind::TaskClosed {
            outcome: TaskOutcome::Abandoned,
            steps: 0,
            returns: 0,
            agent_milliseconds: 10_000,
            human_wait_milliseconds: 0,
        }]
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn abandon_takes_the_open_items_of_the_task_out_of_the_queue() {
    let mut task = task_before_its_first_turn(DIALOG_PLAN);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    let items_before = task.state().attention_items().len();

    let events = task.handle(TaskCommand::Abandon);

    assert_eq!(items_before, 1);
    assert!(matches!(
        kinds(&events)[..],
        [EventKind::TaskClosed {
            outcome: TaskOutcome::Abandoned,
            human_wait_milliseconds: 10_000,
            ..
        }]
    ));
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn abandoned_task_cannot_be_abandoned_again() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.handle(TaskCommand::Abandon);

    let refusal = task.try_handle(TaskCommand::Abandon).unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::TaskClosed { task: TASK_NUMBER }
    );
}
