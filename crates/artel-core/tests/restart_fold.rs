mod task_in_journal;

use artel_core::attention::{AttentionMatter, DecisionOption};
use artel_core::task::{Effect, HarnessNote, ReadySignal, StartOfWork, TaskCommand};
use artel_proto::{AttentionReason, EventKind, MessageDelivery, ProviderFailure};
use task_in_journal::{
    PLAIN_INTERRUPTION, TASK_TITLE, TaskInJournal, kinds, prompt_of, session_for,
    session_for_the_agent_of_the_step,
};

const PLAN_THEN_IMPLEMENT: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
gate = ["cargo test"]
base_gate = false
max_attempts = 1
"#;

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

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn open_session_asked_for_implement() -> Vec<Effect> {
    vec![session_for("implement")]
}

#[test]
fn turn_without_a_result_is_interrupted_and_followed_by_a_new_turn() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    task.start_the_due_turn();

    let events = task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.open_session_for("implement", "claude");

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            PLAIN_INTERRUPTION
        ]
    );
    assert_eq!(events[1].occurrence.turn, Some(1));
    assert_eq!(events[1].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(
        effects_after_the_restart,
        open_session_asked_for_implement()
    );
    let interruption = prompt_of(HarnessNote::Interruption {
        task_title: TASK_TITLE.to_owned(),
        instruction: "Реализуй.".to_owned(),
    });
    assert_eq!(
        task.effects(),
        [Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 2,
            prompt: interruption.clone(),
        }]
    );
    assert_eq!(
        task.render(&interruption),
        "The previous turn was interrupted before it finished. Continue the step.\n\
         \n\
         Task: Подписка с курсором\n\
         \n\
         Реализуй."
    );
}

#[test]
fn ready_signal_given_before_the_interruption_still_starts_the_gate() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    let events = task.restart_the_daemon();

    assert_eq!(kinds(&events)[1], PLAIN_INTERRUPTION);
    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 1, .. }
    ));
}

#[test]
fn turn_that_was_due_and_never_started_keeps_its_number() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);

    let events = task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.open_session_for("implement", "claude");

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(
        effects_after_the_restart,
        open_session_asked_for_implement()
    );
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
fn gate_without_a_result_is_due_again_as_the_same_attempt() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let gate_before_the_restart = task.effects();

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(task.effects(), gate_before_the_restart);
    assert_eq!(
        task.effects(),
        [Effect::RunGate {
            step: "implement".to_owned(),
            attempt: 2,
            commands: vec!["cargo test".to_owned()],
        }]
    );
}

#[test]
fn task_that_waited_for_approval_keeps_waiting_for_it() {
    let mut task = task_before_its_first_turn(PLAN_THEN_IMPLEMENT);
    let raised = task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(task.effects(), []);
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), AttentionReason::Approval);
    assert_eq!(attention_item.number, raised[1].sequence_number);
}

#[test]
fn approval_given_after_the_restart_needs_a_new_session_for_the_next_step() {
    let mut task = task_before_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.restart_the_daemon();

    task.handle(TaskCommand::ApproveStep);

    assert_eq!(task.effects(), open_session_asked_for_implement());
}

#[test]
fn task_that_waited_at_the_attempt_ceiling_keeps_waiting_there() {
    let mut task = task_before_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::ApproveStep);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let red_gate = task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    let raised_by = red_gate[1].sequence_number;

    let events = task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.answer(raised_by, DecisionOption::CONTINUE);

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(effects_after_the_restart, []);
    assert_eq!(
        task.effects(),
        [session_for_the_agent_of_the_step("implement", "claude")]
    );
}

#[test]
fn interrupted_turn_of_a_dialog_step_waits_for_the_human() {
    let mut task = task_before_its_first_turn(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    task.start_the_due_turn();

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            PLAIN_INTERRUPTION
        ]
    );
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn journal_cut_between_the_events_of_one_command_is_completed_after_the_restart() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let moment = task.next_moment();
    let events_of_the_green_gate = task
        .state()
        .decide(
            TaskCommand::RecordGateFinished {
                attempt: 1,
                passed: true,
            },
            moment,
            StartOfWork::Allowed,
        )
        .unwrap();
    task.append_without_applying(events_of_the_green_gate[0].clone());

    let folded = task.folded_from_the_journal();
    let completion = folded.consequences(moment, StartOfWork::Allowed);

    assert_eq!(events_of_the_green_gate.len(), 3);
    assert_eq!(completion, events_of_the_green_gate[1..]);
    assert_eq!(folded.pending_effects(), []);
}

#[test]
fn turn_over_its_limit_that_the_restart_interrupted_still_waits_for_the_human() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    let events = task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.answer(events[2].sequence_number, DecisionOption::RETRY);

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            PLAIN_INTERRUPTION,
            EventKind::AttentionRaised {
                reason: AttentionReason::TurnTimedOut,
            },
        ]
    );
    assert_eq!(effects_after_the_restart, []);
    assert_eq!(task.effects(), open_session_asked_for_implement());
}

#[test]
fn item_about_a_turn_over_its_limit_survives_the_restart() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::RecordTurnTimedOut { turn });
    let raised_by = task.end_turn(turn)[1].sequence_number;

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter, AttentionMatter::TurnTimedOut);
    assert_eq!(attention_item.number, raised_by);
    assert_eq!(task.effects(), []);
}

#[test]
fn restart_in_the_middle_of_a_turn_is_not_counted_as_a_failed_turn() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    for _ in 1..=2 {
        let turn = task.start_the_due_turn();
        task.interrupt_turn(turn, "the agent closed the connection");
        task.open_session_for("implement", "claude");
    }
    task.start_the_due_turn();

    let events = task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.open_session_for("implement", "claude");
    let turn = task.start_the_due_turn();
    task.interrupt_turn(turn, "the agent closed the connection");

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            PLAIN_INTERRUPTION
        ]
    );
    assert_eq!(
        effects_after_the_restart,
        open_session_asked_for_implement()
    );
    assert!(matches!(
        task.only_attention_item().matter,
        AttentionMatter::TurnsKeepFailing {
            failed_turns_in_a_row: 3,
            ..
        }
    ));
}

#[test]
fn stopped_turn_that_the_restart_interrupted_waits_for_a_message_and_keeps_its_note() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    task.start_the_due_turn();
    task.handle(TaskCommand::Stop);

    task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    task.open_session_for("implement", "claude");

    assert_eq!(effects_after_the_restart, []);
    assert_eq!(task.state().attention_items(), []);
    assert!(matches!(
        task.due_prompt().notes[..],
        [HarnessNote::Interruption { .. }]
    ));
}

fn task_paused_by_its_provider() -> TaskInJournal {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);
    task
}

#[test]
fn pause_that_has_not_ended_goes_on_after_the_restart() {
    let mut task = task_paused_by_its_provider();
    let effects_before_the_restart = task.effects();

    let events = task.restart_the_daemon();

    assert!(matches!(
        effects_before_the_restart[..],
        [Effect::WaitForTheProvider { .. }]
    ));
    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(task.effects(), effects_before_the_restart);
}

#[test]
fn pause_that_ended_while_the_daemon_was_down_gives_a_turn_at_once() {
    let mut task = task_paused_by_its_provider();
    for _ in 1..=3 {
        task.next_moment();
    }

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            EventKind::ProviderPauseEnded
        ]
    );
    assert_eq!(task.effects(), open_session_asked_for_implement());
}

#[test]
fn count_of_the_pauses_survives_the_restart() {
    let mut task = task_paused_by_its_provider();
    task.restart_the_daemon();
    task.let_time_pass(30);
    task.open_session_for("implement", "claude");
    let turn = task.start_the_due_turn();

    let events = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);

    let EventKind::TurnInterrupted {
        next_turn_at: Some(next_turn_at),
        ..
    } = events[0].occurrence.kind
    else {
        panic!("no pause: {events:?}");
    };
    let pause = next_turn_at.duration_since(events[0].occurrence.time);
    assert_eq!(pause.as_secs(), 60);
}

#[test]
fn step_keeps_the_agent_that_worked_on_it_after_the_restart() {
    let mut task = task_before_its_first_turn(IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();
    task.call_a_tool(turn);

    task.restart_the_daemon();

    assert_eq!(
        task.effects(),
        [session_for_the_agent_of_the_step("implement", "claude")]
    );
}
