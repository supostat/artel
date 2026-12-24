mod task_in_journal;

use artel_core::attention::{AgentQuestion, AttentionAnswer, DecisionOption};
use artel_core::task::{
    Effect, HarnessNote, QuestionAnswer, ReadySignal, TaskCommand, TaskCommandRefusal,
};
use artel_proto::{AttentionReason, EventKind, MessageDelivery, TaskOutcome};
use task_in_journal::{TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds};

const STEP_WITHOUT_CONDITIONS: &str = r#"
name = "feature"

[[step]]
id = "note"
instruction = "Запиши находки."
"#;

const PLAN_WITH_APPROVAL: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
"#;

const IMPLEMENT_WITH_ONE_ATTEMPT: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
max_attempts = 1
"#;

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_in_its_first_turn(template: &str) -> (TaskInJournal, u64) {
    let mut task = task_before_its_first_turn(template);
    let turn = task.start_the_due_turn();
    (task, turn)
}

fn task_with_a_message_queued_during_its_first_turn() -> (TaskInJournal, u64, u64) {
    let (mut task, turn) = task_in_its_first_turn(STEP_WITHOUT_CONDITIONS);
    let message = task.queue_message(MessageDelivery::AfterTurn, "Не трогай схему журнала.");
    (task, turn, message)
}

fn texts_of_the_queue(task: &TaskInJournal) -> Vec<String> {
    task.state()
        .queued_messages()
        .into_iter()
        .map(|message| task.body_text(message.text().unwrap()))
        .collect()
}

#[test]
fn message_for_after_the_turn_waits_in_the_queue_while_the_turn_runs() {
    let (mut task, _) = task_in_its_first_turn(STEP_WITHOUT_CONDITIONS);

    let events = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::AfterTurn,
        },
        "Не трогай схему журнала.",
    );

    assert_eq!(
        kinds(&events),
        [EventKind::MessageQueued {
            delivery: MessageDelivery::AfterTurn
        }]
    );
    assert_eq!(events[0].occurrence.step.as_deref(), Some("note"));
    let queued_messages = task.state().queued_messages();
    assert_eq!(queued_messages.len(), 1);
    assert_eq!(queued_messages[0].number(), events[0].sequence_number);
    assert_eq!(queued_messages[0].delivery(), MessageDelivery::AfterTurn);
    assert_eq!(texts_of_the_queue(&task), ["Не трогай схему журнала."]);
    assert_eq!(task.effects(), []);
}

#[test]
fn queued_message_goes_as_a_new_turn_when_the_turn_ends() {
    let (mut task, turn, _) = task_with_a_message_queued_during_its_first_turn();

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, []);
    assert_eq!(prompt.answers, []);
    assert_eq!(prompt.messages.len(), 1);
    assert_eq!(task.render(&prompt), "Не трогай схему журнала.");
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn started_turn_marks_the_message_delivered_and_empties_the_queue() {
    let (mut task, turn, message) = task_with_a_message_queued_during_its_first_turn();
    task.end_turn(turn);

    let events = task.handle(TaskCommand::RecordTurnStarted { turn: 2 });

    assert_eq!(
        kinds(&events),
        [
            EventKind::TurnStarted,
            EventKind::MessageDelivered { message }
        ]
    );
    assert_eq!(events[1].occurrence.turn, Some(2));
    assert!(task.state().queued_messages().is_empty());
}

#[test]
fn message_edited_before_it_is_sent_goes_in_its_new_wording() {
    let (mut task, turn, message) = task_with_a_message_queued_during_its_first_turn();

    let events = task.handle_with_output(
        TaskCommand::EditMessage { message },
        "Схему журнала можно расширять, но не ломать.",
    );
    task.end_turn(turn);

    assert_eq!(kinds(&events), [EventKind::MessageEdited { message }]);
    assert_eq!(
        task.render(&task.due_prompt()),
        "Схему журнала можно расширять, но не ломать."
    );
}

#[test]
fn message_removed_before_it_is_sent_never_reaches_the_agent() {
    let (mut task, turn, message) = task_with_a_message_queued_during_its_first_turn();

    let events = task.handle(TaskCommand::RemoveMessage { message });
    let ended = task.end_turn(turn);

    assert_eq!(kinds(&events), [EventKind::MessageRemoved { message }]);
    assert!(task.state().queued_messages().is_empty());
    assert_eq!(
        kinds(&ended)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::NoReadySignal
        }
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn sent_message_can_be_neither_edited_nor_removed() {
    let (mut task, turn, message) = task_with_a_message_queued_during_its_first_turn();
    task.end_turn(turn);
    task.start_the_due_turn();

    let edit = task
        .try_handle(TaskCommand::EditMessage { message })
        .unwrap_err();
    let removal = task
        .try_handle(TaskCommand::RemoveMessage { message })
        .unwrap_err();

    let no_such_queued_message = TaskCommandRefusal::NoSuchQueuedMessage {
        task: TASK_NUMBER,
        message,
    };
    assert_eq!(edit, no_such_queued_message);
    assert_eq!(removal, no_such_queued_message);
}

#[test]
fn several_messages_go_in_one_turn_in_the_order_they_were_queued() {
    let (mut task, turn, _) = task_with_a_message_queued_during_its_first_turn();
    task.queue_message(MessageDelivery::AfterTurn, "И добавь тест на обрыв.");

    task.end_turn(turn);

    assert_eq!(
        task.render(&task.due_prompt()),
        "Не трогай схему журнала.\n\nИ добавь тест на обрыв."
    );
}

#[test]
fn message_for_now_stops_the_running_turn() {
    let (mut task, turn) = task_in_its_first_turn(STEP_WITHOUT_CONDITIONS);

    let events = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::Now,
        },
        "Стоп, сначала прочитай спеку.",
    );

    assert_eq!(
        kinds(&events),
        [
            EventKind::MessageQueued {
                delivery: MessageDelivery::Now
            },
            EventKind::TurnStopped,
        ]
    );
    assert_eq!(events[1].occurrence.turn, Some(turn));
    assert_eq!(task.effects(), [Effect::CancelTurn { turn }]);
}

#[test]
fn turn_stopped_for_a_message_gives_way_to_a_turn_with_that_message() {
    let (mut task, turn) = task_in_its_first_turn(STEP_WITHOUT_CONDITIONS);
    task.queue_message(MessageDelivery::Now, "Стоп, сначала прочитай спеку.");

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.state().current_step().unwrap().id, "note");
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
    assert_eq!(
        task.render(&task.due_prompt()),
        "Стоп, сначала прочитай спеку."
    );
}

#[test]
fn message_for_after_the_turn_does_not_stop_the_turn() {
    let (task, _, _) = task_with_a_message_queued_during_its_first_turn();

    assert_eq!(task.effects(), []);
    assert!(
        !kinds(&task.events()).contains(&EventKind::TurnStopped),
        "{:?}",
        kinds(&task.events())
    );
}

#[test]
fn ready_signal_of_a_turn_stopped_for_a_message_starts_no_gate() {
    let (mut task, turn) = task_in_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.queue_message(MessageDelivery::Now, "Рано, тест на обрыв не написан.");

    task.end_turn(turn);

    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn message_for_now_without_a_running_turn_joins_the_turn_that_is_due() {
    let mut task = task_before_its_first_turn(STEP_WITHOUT_CONDITIONS);

    let events = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::Now,
        },
        "Пиши коротко.",
    );

    assert_eq!(
        kinds(&events),
        [EventKind::MessageQueued {
            delivery: MessageDelivery::Now
        }]
    );
    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [HarnessNote::Instruction {
            task_title: TASK_TITLE.to_owned(),
            instruction: "Запиши находки.".to_owned(),
        }]
    );
    assert_eq!(
        task.render(&prompt),
        "Task: Подписка с курсором\n\nЗапиши находки.\n\nПиши коротко."
    );
}

#[test]
fn message_sent_while_the_step_waits_for_approval_is_delivered_after_the_decision() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.queue_message(MessageDelivery::Now, "В плане нет раздела про откат.");
    let effects_before_the_decision = task.effects();
    task.handle(TaskCommand::RejectStep);

    assert_eq!(effects_before_the_decision, []);
    let prompt = task.due_prompt();
    assert!(matches!(
        prompt.notes[..],
        [HarnessNote::Rework { .. }, HarnessNote::Instruction { .. }]
    ));
    assert!(
        task.render(&prompt)
            .ends_with("Составь план.\n\nВ плане нет раздела про откат."),
        "{}",
        task.render(&prompt)
    );
}

#[test]
fn message_sent_while_the_agent_waits_for_an_answer_goes_with_the_answer() {
    let (mut task, turn) = task_in_its_first_turn(PLAN_WITH_APPROVAL);
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: AgentQuestion {
            question: "Нужен ли раздел про откат?".to_owned(),
            options: vec!["Да".to_owned(), "Нет".to_owned()],
            recommended: None,
            rationale: None,
        },
    });
    task.end_turn(turn);

    task.queue_message(MessageDelivery::AfterTurn, "И про миграцию тоже.");
    let effects_before_the_answer = task.effects();
    task.answer(asked[1].sequence_number, "1");

    assert_eq!(effects_before_the_answer, []);
    let prompt = task.due_prompt();
    assert_eq!(
        prompt.answers,
        [QuestionAnswer {
            question: "Нужен ли раздел про откат?".to_owned(),
            answer: "Да".to_owned(),
        }]
    );
    assert_eq!(
        task.render(&prompt),
        "The human answered your question \"Нужен ли раздел про откат?\": Да\n\nИ про миграцию тоже."
    );
}

#[test]
fn message_sent_at_the_attempt_ceiling_goes_with_the_turn_about_the_gate() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let red_gate = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");

    task.queue_message(MessageDelivery::AfterTurn, "Смотри тест на обрыв.");
    let effects_at_the_ceiling = task.effects();
    task.answer(red_gate[1].sequence_number, DecisionOption::CONTINUE);

    assert_eq!(effects_at_the_ceiling, []);
    let prompt = task.due_prompt();
    assert!(matches!(
        prompt.notes[..],
        [HarnessNote::GateFailure { attempt: 1, .. }]
    ));
    assert!(
        task.render(&prompt).ends_with("\n\nСмотри тест на обрыв."),
        "{}",
        task.render(&prompt)
    );
}

#[test]
fn ready_signal_of_a_turn_with_a_waiting_message_starts_no_gate() {
    let (mut task, turn) = task_in_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.queue_message(MessageDelivery::AfterTurn, "Сначала тест на обрыв.");

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [HarnessNote::ReadySignalDropped]);
    assert!(
        task.render(&prompt)
            .ends_with("has to be signalled ready again.\n\nСначала тест на обрыв."),
        "{}",
        task.render(&prompt)
    );
}

#[test]
fn ready_signal_of_a_turn_with_a_waiting_message_raises_no_approval() {
    let (mut task, turn) = task_in_its_first_turn(PLAN_WITH_APPROVAL);
    task.queue_message(MessageDelivery::AfterTurn, "В плане нет раздела про откат.");
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    let events = task.end_turn(turn);

    assert!(matches!(kinds(&events)[..], [EventKind::TurnEnded { .. }]));
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.due_prompt().notes, [HarnessNote::ReadySignalDropped]);
}

#[test]
fn last_step_stays_open_until_the_waiting_message_is_read_and_the_signal_is_given_again() {
    let (mut task, turn) = task_in_its_first_turn(STEP_WITHOUT_CONDITIONS);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.queue_message(MessageDelivery::AfterTurn, "Допиши вывод.");
    task.end_turn(turn);
    let outcome_after_the_dropped_signal = task.state().outcome();

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(outcome_after_the_dropped_signal, None);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert!(task.state().queued_messages().is_empty());
    assert!(
        !kinds(&task.events())
            .iter()
            .any(|kind| matches!(kind, EventKind::MessageRemoved { .. })),
        "{:?}",
        kinds(&task.events())
    );
}

#[test]
fn green_gate_is_set_aside_when_a_message_came_while_it_ran() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_ONE_ATTEMPT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё обрыв.");

    let events = task.finish_the_gate(true);
    let prompt_after_the_gate = task.due_prompt();
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(kinds(&events), [EventKind::GateFinished { passed: true }]);
    assert_eq!(
        prompt_after_the_gate.notes,
        [HarnessNote::ReadySignalDropped]
    );
    assert!(
        task.render(&prompt_after_the_gate)
            .ends_with("\n\nПроверь ещё обрыв."),
        "{}",
        task.render(&prompt_after_the_gate)
    );
    assert_eq!(task.state().outcome(), None);
    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 2, .. }
    ));
}

#[test]
fn ready_signal_of_the_human_is_refused_while_messages_wait() {
    let (mut task, _, _) = task_with_a_message_queued_during_its_first_turn();
    task.queue_message(MessageDelivery::AfterTurn, "И добавь тест на обрыв.");

    let refusal = task
        .try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman))
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::MessagesNotReadYet {
            task: TASK_NUMBER,
            messages: 2,
        }
    );
    assert_eq!(
        refusal.to_string(),
        "task 1 holds unsent messages in its queue (2): \
         the agent reads them before the step goes on, or remove them"
    );
}

#[test]
fn approval_is_refused_while_a_message_waits_and_taken_once_the_message_is_removed() {
    let mut task = task_before_its_first_turn(PLAN_WITH_APPROVAL);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let approval_item = task.only_attention_item().number;
    let message = task.queue_message(MessageDelivery::AfterTurn, "В плане нет раздела про откат.");

    let approval_by_command = task.try_handle(TaskCommand::ApproveStep).unwrap_err();
    let approval_by_answer = task
        .try_handle(TaskCommand::AnswerAttention {
            attention: approval_item,
            answer: AttentionAnswer::option(DecisionOption::APPROVE),
        })
        .unwrap_err();
    task.handle(TaskCommand::RemoveMessage { message });
    task.handle(TaskCommand::ApproveStep);

    let one_message_waits = TaskCommandRefusal::MessagesNotReadYet {
        task: TASK_NUMBER,
        messages: 1,
    };
    assert_eq!(approval_by_command, one_message_waits);
    assert_eq!(approval_by_answer, one_message_waits);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn abandoned_task_removes_the_messages_it_never_sent() {
    let (mut task, _, message) = task_with_a_message_queued_during_its_first_turn();

    let events = task.handle(TaskCommand::Abandon);

    assert!(
        matches!(
            kinds(&events)[..],
            [
                EventKind::TaskClosed {
                    outcome: TaskOutcome::Abandoned,
                    ..
                },
                EventKind::MessageRemoved { message: removed },
            ] if removed == message
        ),
        "{:?}",
        kinds(&events)
    );
    assert!(task.state().queued_messages().is_empty());
    assert_eq!(task.folded_from_the_journal(), *task.state());
}

#[test]
fn closed_task_takes_no_message() {
    let mut task = task_before_its_first_turn(STEP_WITHOUT_CONDITIONS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let refusal = task
        .try_handle(TaskCommand::QueueMessage {
            delivery: MessageDelivery::AfterTurn,
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::TaskClosed { task: TASK_NUMBER }
    );
}
