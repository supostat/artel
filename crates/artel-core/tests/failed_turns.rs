mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionMatter, DecisionOption};
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_proto::{AttentionReason, Event, EventKind, MessageDelivery, StepMode, TaskOutcome};
use task_in_journal::{TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds, prompt_of};

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
"#;

const DIALOG_PLAN: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
mode = "dialog"
approve = true
"#;

const CONNECTION_LOST: &str = "the agent closed the connection";

fn task_with_a_session(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn start_a_turn(task: &mut TaskInJournal) -> u64 {
    if matches!(task.effects()[..], [Effect::OpenSession { .. }]) {
        task.open_session_for("implement", "claude");
    }
    task.start_the_due_turn()
}

fn fail_a_turn(task: &mut TaskInJournal, failure: &str) -> Vec<Event> {
    let turn = start_a_turn(task);
    task.interrupt_turn(turn, failure)
}

fn task_after_three_failed_turns() -> (TaskInJournal, u64) {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);
    let events = fail_a_turn(&mut task, "please log in again");
    (task, events[1].sequence_number)
}

fn task_after_a_turn_over_its_limit(template: &str) -> (TaskInJournal, u64) {
    let mut task = task_with_a_session(template);
    if task.effects().is_empty() {
        task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    }
    let turn = start_a_turn(&mut task);
    task.handle(TaskCommand::RecordTurnTimedOut { turn });
    let events = task.end_turn(turn);
    (task, events[1].sequence_number)
}

fn interruption_of(instruction: &str) -> HarnessNote {
    HarnessNote::Interruption {
        task_title: TASK_TITLE.to_owned(),
        instruction: instruction.to_owned(),
    }
}

fn raised(reason: AttentionReason) -> EventKind {
    EventKind::AttentionRaised { reason }
}

fn reasons_of_open_items(task: &TaskInJournal) -> Vec<AttentionReason> {
    task.state()
        .attention_items()
        .iter()
        .map(|attention_item| attention_item.matter.reason())
        .collect()
}

fn failed_turns_and_the_last_failure(task: &TaskInJournal) -> (u64, String) {
    let AttentionMatter::TurnsKeepFailing {
        failed_turns_in_a_row,
        last_failure: Some(last_failure),
    } = task.only_attention_item().matter
    else {
        panic!("no item about failing turns: {:?}", task.state());
    };
    (failed_turns_in_a_row, task.body_text(&last_failure))
}

#[test]
fn turn_over_its_limit_that_the_agent_ended_waits_for_the_human() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn(&mut task);

    let timed_out = task.handle(TaskCommand::RecordTurnTimedOut { turn });
    let effects_before_the_end = task.effects();
    let ended = task.end_turn(turn);

    assert_eq!(kinds(&timed_out), [EventKind::TurnTimedOut]);
    assert_eq!(timed_out[0].occurrence.turn, Some(1));
    assert_eq!(timed_out[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(effects_before_the_end, []);
    assert_eq!(kinds(&ended)[1..], [raised(AttentionReason::TurnTimedOut)]);
    assert_eq!(
        task.only_attention_item().matter,
        AttentionMatter::TurnTimedOut
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn turn_over_its_limit_that_was_interrupted_waits_for_the_human() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn(&mut task);
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    let events = task.interrupt_turn(turn, "the agent did not answer the cancel");

    assert_eq!(
        kinds(&events),
        [
            EventKind::TurnInterrupted,
            raised(AttentionReason::TurnTimedOut)
        ]
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn retry_after_a_turn_over_its_limit_gives_a_turn_with_the_instruction() {
    let (mut task, raised_by) = task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE);

    let events = task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: Some(DecisionOption::RETRY.to_owned()),
            text: None,
        }]
    );
    assert_eq!(
        task.only_effect(),
        Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 2,
            prompt: prompt_of(interruption_of("Реализуй.")),
        }
    );
    task.start_the_due_turn();
    assert_eq!(reasons_of_open_items(&task), []);
}

#[test]
fn abandon_closes_the_task_after_a_timeout_and_after_failing_turns() {
    for (mut task, raised_by) in [
        task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE),
        task_after_three_failed_turns(),
    ] {
        task.answer(raised_by, DecisionOption::ABANDON);

        assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
        assert_eq!(task.effects(), [Effect::FoldCopy]);
    }
}

#[test]
fn items_about_failed_turns_take_only_retry_and_abandon() {
    for (mut task, raised_by) in [
        task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE),
        task_after_three_failed_turns(),
    ] {
        let wrong_option = task.try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: AttentionAnswer::option(DecisionOption::CONTINUE),
        });
        let words = task.try_handle(TaskCommand::AnswerAttention {
            attention: raised_by,
            answer: AttentionAnswer::Text("Продолжай.".to_owned()),
        });

        assert_eq!(
            wrong_option.unwrap_err(),
            TaskCommandRefusal::NoSuchOption {
                task: TASK_NUMBER,
                attention: raised_by,
                option: DecisionOption::CONTINUE.to_owned(),
            }
        );
        assert_eq!(
            words.unwrap_err(),
            TaskCommandRefusal::AnswerNotAccepted {
                task: TASK_NUMBER,
                attention: raised_by,
            }
        );
    }
}

#[test]
fn first_and_second_failed_turns_are_followed_by_a_new_turn() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);

    for turn_after_the_failure in [2, 3] {
        let events = fail_a_turn(&mut task, CONNECTION_LOST);
        let effects_after_the_failure = task.effects();
        task.open_session_for("implement", "claude");

        assert_eq!(kinds(&events), [EventKind::TurnInterrupted]);
        assert_eq!(
            effects_after_the_failure,
            [Effect::OpenSession {
                role: "implement".to_owned()
            }]
        );
        assert_eq!(
            task.only_effect(),
            Effect::StartTurn {
                step: "implement".to_owned(),
                turn: turn_after_the_failure,
                prompt: prompt_of(interruption_of("Реализуй.")),
            }
        );
    }
}

#[test]
fn third_failed_turn_in_a_row_is_shown_to_the_human_with_its_reason() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);

    let events = fail_a_turn(&mut task, "please log in again");

    assert_eq!(
        kinds(&events),
        [
            EventKind::TurnInterrupted,
            raised(AttentionReason::TurnsKeepFailing)
        ]
    );
    assert_eq!(
        failed_turns_and_the_last_failure(&task),
        (3, "please log in again".to_owned())
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn retry_after_failing_turns_starts_the_count_anew() {
    let (mut task, raised_by) = task_after_three_failed_turns();

    task.answer(raised_by, DecisionOption::RETRY);
    fail_a_turn(&mut task, CONNECTION_LOST);
    let fifth_failure = fail_a_turn(&mut task, CONNECTION_LOST);
    let sixth_failure = fail_a_turn(&mut task, CONNECTION_LOST);

    assert_eq!(kinds(&fifth_failure), [EventKind::TurnInterrupted]);
    assert_eq!(
        kinds(&sixth_failure)[1..],
        [raised(AttentionReason::TurnsKeepFailing)]
    );
    assert_eq!(failed_turns_and_the_last_failure(&task).0, 3);
}

#[test]
fn ended_turn_starts_the_count_anew() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);
    let ended_turn = start_a_turn(&mut task);
    task.end_turn(ended_turn);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");

    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);
    let items_after_two_more_failures = reasons_of_open_items(&task);
    fail_a_turn(&mut task, CONNECTION_LOST);

    assert_eq!(items_after_two_more_failures, []);
    assert_eq!(failed_turns_and_the_last_failure(&task).0, 3);
}

#[test]
fn turn_over_its_limit_and_stopped_turn_are_not_counted_as_failed() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);

    let turn_over_its_limit = start_a_turn(&mut task);
    task.handle(TaskCommand::RecordTurnTimedOut {
        turn: turn_over_its_limit,
    });
    task.interrupt_turn(turn_over_its_limit, CONNECTION_LOST);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    let stopped_turn = start_a_turn(&mut task);
    task.handle(TaskCommand::Stop);
    task.interrupt_turn(stopped_turn, CONNECTION_LOST);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    fail_a_turn(&mut task, CONNECTION_LOST);

    assert_eq!(failed_turns_and_the_last_failure(&task).0, 3);
}

#[test]
fn message_of_the_human_closes_the_item_and_takes_the_waiting_note() {
    for (mut task, raised_by) in [
        task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE),
        task_after_three_failed_turns(),
    ] {
        let message = task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");

        let resolution = task.events().pop().unwrap();
        assert_eq!(
            resolution.occurrence.kind,
            EventKind::AttentionResolved {
                raised: raised_by,
                choice: None,
                text: None,
            }
        );
        assert!(resolution.sequence_number > message);
        if matches!(task.only_effect(), Effect::OpenSession { .. }) {
            task.open_session_for("implement", "claude");
        }
        let prompt = task.due_prompt();
        assert_eq!(prompt.notes, [interruption_of("Реализуй.")]);
        assert_eq!(prompt.messages.len(), 1);
    }
}

#[test]
fn removed_message_brings_the_item_back() {
    let (mut task, _) = task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE);
    let message = task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");

    let events = task.handle(TaskCommand::RemoveMessage { message });

    assert_eq!(kinds(&events)[1..], [raised(AttentionReason::TurnTimedOut)]);
    assert_eq!(task.effects(), []);
}

#[test]
fn message_queued_before_the_timeout_starts_the_next_turn_without_an_item() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn(&mut task);
    task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    task.end_turn(turn);

    assert_eq!(reasons_of_open_items(&task), []);
    assert_eq!(task.due_prompt().notes, [interruption_of("Реализуй.")]);
}

#[test]
fn stop_of_the_human_wins_over_the_timeout() {
    for stop_comes_first in [true, false] {
        let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
        let turn = start_a_turn(&mut task);
        let mut commands = vec![TaskCommand::Stop, TaskCommand::RecordTurnTimedOut { turn }];
        if !stop_comes_first {
            commands.reverse();
        }
        for command in commands {
            task.handle(command);
        }

        task.interrupt_turn(turn, CONNECTION_LOST);

        assert_eq!(reasons_of_open_items(&task), []);
        assert_eq!(task.effects(), []);
    }
}

#[test]
fn stopped_and_interrupted_turn_waits_for_a_message_and_keeps_its_note() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn(&mut task);
    task.handle(TaskCommand::Stop);

    let events = task.interrupt_turn(turn, CONNECTION_LOST);
    let effects_after_the_interruption = task.effects();
    task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");
    task.open_session_for("implement", "claude");

    assert_eq!(kinds(&events), [EventKind::TurnInterrupted]);
    assert_eq!(effects_after_the_interruption, []);
    assert_eq!(task.due_prompt().notes, [interruption_of("Реализуй.")]);
}

#[test]
fn ready_signal_wins_over_the_timeout() {
    for signal_comes_first in [true, false] {
        let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
        let turn = start_a_turn(&mut task);
        let mut commands = vec![
            TaskCommand::SignalReady(ReadySignal::FromAgent { turn }),
            TaskCommand::RecordTurnTimedOut { turn },
        ];
        if !signal_comes_first {
            commands.reverse();
        }
        for command in commands {
            task.handle(command);
        }

        task.interrupt_turn(turn, "the agent did not answer the cancel");

        assert_eq!(reasons_of_open_items(&task), []);
        assert!(matches!(
            task.only_effect(),
            Effect::RunGate { attempt: 1, .. }
        ));
    }
}

#[test]
fn reason_of_a_blocked_agent_wins_over_the_timeout() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn(&mut task);
    task.handle(TaskCommand::ReportBlocked {
        turn,
        reason: "Нет доступа к реестру пакетов.".to_owned(),
    });
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    task.end_turn(turn);

    assert_eq!(reasons_of_open_items(&task), [AttentionReason::Blocked]);
}

#[test]
fn turn_of_a_dialog_over_its_limit_is_shown_and_retry_gives_it_a_turn() {
    let (mut task, raised_by) = task_after_a_turn_over_its_limit(DIALOG_PLAN);
    let effects_before_the_answer = task.effects();

    task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(effects_before_the_answer, []);
    assert_eq!(task.due_prompt().notes, [interruption_of("Составь план.")]);
}

#[test]
fn failed_turns_of_a_dialog_leave_their_words_and_never_ask() {
    let mut task = task_with_a_session(DIALOG_PLAN);

    for _ in 1..=4 {
        task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
        let events = fail_a_turn(&mut task, CONNECTION_LOST);

        assert_eq!(kinds(&events), [EventKind::TurnInterrupted]);
        assert_eq!(task.effects(), []);
    }

    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    task.open_session_for("implement", "claude");
    let prompt = task.due_prompt();
    let [
        interruption,
        HarnessNote::WordsOfTheInterruptedTurn { messages, .. },
    ] = &prompt.notes[..]
    else {
        panic!("the words of the failed turns are lost: {prompt:?}");
    };
    assert_eq!(interruption, &interruption_of("Составь план."));
    assert_eq!(messages.len(), 4);
}

#[test]
fn switch_to_a_dialog_closes_the_item_about_failing_turns_and_keeps_the_one_about_the_limit() {
    let (mut failing, raised_by) = task_after_three_failed_turns();
    let (mut over_its_limit, _) = task_after_a_turn_over_its_limit(IMPLEMENT_WITH_A_GATE);
    let to_a_dialog = TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    };

    let events = failing.handle(to_a_dialog.clone());
    over_its_limit.handle(to_a_dialog);

    assert_eq!(
        kinds(&events)[1..],
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: None,
            text: None,
        }]
    );
    assert_eq!(failing.effects(), []);
    assert_eq!(
        reasons_of_open_items(&over_its_limit),
        [AttentionReason::TurnTimedOut]
    );
}

#[test]
fn timeout_of_a_past_turn_is_recorded_and_changes_nothing() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    start_a_turn(&mut task);
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::RecordTurnTimedOut { turn: 1 });

    assert_eq!(kinds(&events), [EventKind::TurnTimedOut]);
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(task.state(), &state_before);
}

#[test]
fn turn_that_an_earlier_daemon_started_after_three_failures_is_read_from_its_journal() {
    let mut task = task_with_a_session(IMPLEMENT_WITH_A_GATE);
    fail_a_turn(&mut task, CONNECTION_LOST);
    fail_a_turn(&mut task, CONNECTION_LOST);
    let third_turn = start_a_turn(&mut task);
    let mut turn_started = task.events().pop().unwrap().occurrence;
    let moment = task.next_moment();
    let third_failure = task
        .state()
        .decide(
            TaskCommand::RecordTurnInterrupted { turn: third_turn },
            moment,
        )
        .unwrap()
        .remove(0);
    task.append_without_applying(third_failure);
    turn_started.turn = Some(third_turn + 1);
    turn_started.time = task.next_moment();
    task.append_without_applying(turn_started);

    let folded = task.folded_from_the_journal();

    assert_eq!(folded.last_turn(), 4);
    assert_eq!(folded.attention_items(), []);
}
