mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionMatter, DecisionOption};
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_proto::{
    AttentionReason, Event, EventKind, MessageDelivery, ProviderFailure, StepMode, TaskOutcome,
};
use task_in_journal::{
    PROVIDER_FAILURE_TEXT, TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds, prompt_of, session_for,
};

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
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

const SIGNED_OUT: EventKind = EventKind::TurnInterrupted {
    failure: Some(ProviderFailure::SignInRequired),
    next_agent: None,
    next_turn_at: None,
};

const RAISED: EventKind = EventKind::AttentionRaised {
    reason: AttentionReason::SignInRequired,
};

fn task_in_its_first_turn(template: &str) -> (TaskInJournal, u64) {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    if task.effects().is_empty() {
        task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    }
    let turn = task.start_the_due_turn();
    (task, turn)
}

fn start_a_new_turn(task: &mut TaskInJournal) -> u64 {
    task.open_session_for("implement", "claude");
    task.start_the_due_turn()
}

fn sign_out(task: &mut TaskInJournal, turn: u64) -> Vec<Event> {
    task.refuse_the_turn(turn, ProviderFailure::SignInRequired, &["claude", "codex"])
}

fn task_of_a_signed_out_agent(template: &str) -> (TaskInJournal, u64) {
    let (mut task, turn) = task_in_its_first_turn(template);
    let events = sign_out(&mut task, turn);
    (task, events[1].sequence_number)
}

fn reasons_of_open_items(task: &TaskInJournal) -> Vec<AttentionReason> {
    task.state()
        .attention_items()
        .iter()
        .map(|attention_item| attention_item.matter.reason())
        .collect()
}

#[test]
fn first_refusal_calls_the_human_in_both_modes_and_engages_nobody_else() {
    for template in [IMPLEMENT_WITH_A_GATE, DIALOG_PLAN] {
        let (mut task, turn) = task_in_its_first_turn(template);

        let events = sign_out(&mut task, turn);

        assert_eq!(kinds(&events), [SIGNED_OUT, RAISED]);
        assert_eq!(task.effects(), []);
        let AttentionMatter::SignInRequired {
            agent,
            failure: Some(failure),
        } = task.only_attention_item().matter
        else {
            panic!("no item about the sign-in: {:?}", task.state());
        };
        assert_eq!(agent.as_deref(), Some("claude"));
        assert_eq!(task.body_text(&failure), PROVIDER_FAILURE_TEXT);
    }
}

#[test]
fn retry_gives_the_step_another_turn() {
    let (mut task, raised_by) = task_of_a_signed_out_agent(IMPLEMENT_WITH_A_GATE);

    task.answer(raised_by, DecisionOption::RETRY);
    let effects_after_the_answer = task.effects();
    task.open_session_for("implement", "claude");

    assert_eq!(effects_after_the_answer, [session_for("implement")]);
    assert_eq!(
        task.only_effect(),
        Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 2,
            prompt: prompt_of(HarnessNote::Interruption {
                task_title: TASK_TITLE.to_owned(),
                instruction: "Реализуй.".to_owned(),
            }),
        }
    );
    assert_eq!(reasons_of_open_items(&task), []);
}

#[test]
fn retry_starts_a_turn_of_a_dialog() {
    let (mut task, raised_by) = task_of_a_signed_out_agent(DIALOG_PLAN);

    task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn abandon_closes_the_task() {
    let (mut task, raised_by) = task_of_a_signed_out_agent(IMPLEMENT_WITH_A_GATE);

    task.answer(raised_by, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
}

#[test]
fn item_takes_only_retry_and_abandon() {
    let (mut task, raised_by) = task_of_a_signed_out_agent(IMPLEMENT_WITH_A_GATE);

    let wrong_option = task.try_handle(TaskCommand::AnswerAttention {
        attention: raised_by,
        answer: AttentionAnswer::option(DecisionOption::CONTINUE),
    });
    let words = task.try_handle(TaskCommand::AnswerAttention {
        attention: raised_by,
        answer: AttentionAnswer::Text("Я вошёл.".to_owned()),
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

#[test]
fn message_of_the_human_closes_the_item_and_starts_a_turn() {
    let (mut task, _) = task_of_a_signed_out_agent(IMPLEMENT_WITH_A_GATE);

    task.queue_message(MessageDelivery::AfterTurn, "Я вошёл, продолжай.");

    assert_eq!(reasons_of_open_items(&task), []);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn item_outlives_the_switch_of_the_mode_and_the_restart() {
    let (mut task, raised_by) = task_of_a_signed_out_agent(IMPLEMENT_WITH_A_GATE);

    for mode in [StepMode::Dialog, StepMode::Auto] {
        task.handle(TaskCommand::SwitchMode { mode });
    }
    task.restart_the_daemon();

    assert_eq!(task.only_attention_item().number, raised_by);
    assert_eq!(task.effects(), []);
}

#[test]
fn refusals_for_the_sign_in_are_not_counted_as_failed_turns() {
    let (mut task, first_turn) = task_in_its_first_turn(IMPLEMENT_WITH_A_GATE);
    task.interrupt_turn(first_turn, CONNECTION_LOST);
    for _ in 1..=3 {
        let turn = start_a_new_turn(&mut task);
        let raised_by = sign_out(&mut task, turn)[1].sequence_number;
        task.answer(raised_by, DecisionOption::RETRY);
    }

    let turn = start_a_new_turn(&mut task);
    let second_failure = task.interrupt_turn(turn, CONNECTION_LOST);
    let turn = start_a_new_turn(&mut task);
    let third_failure = task.interrupt_turn(turn, CONNECTION_LOST);

    assert_eq!(second_failure.len(), 1);
    assert_eq!(
        kinds(&third_failure)[1..],
        [EventKind::AttentionRaised {
            reason: AttentionReason::TurnsKeepFailing,
        }]
    );
}

#[test]
fn stop_signal_and_timeout_win_over_the_refusal() {
    for (command_of_the_running_turn, open_items) in [
        (TaskCommand::Stop, vec![]),
        (
            TaskCommand::SignalReady(ReadySignal::FromAgent { turn: 1 }),
            vec![],
        ),
        (
            TaskCommand::RecordTurnTimedOut { turn: 1 },
            vec![AttentionReason::TurnTimedOut],
        ),
    ] {
        let (mut task, turn) = task_in_its_first_turn(IMPLEMENT_WITH_A_GATE);
        task.handle(command_of_the_running_turn);

        sign_out(&mut task, turn);

        assert_eq!(reasons_of_open_items(&task), open_items);
    }
}
