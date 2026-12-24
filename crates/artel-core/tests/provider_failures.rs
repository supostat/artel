mod task_in_journal;

use artel_core::attention::{AgentQuestion, AttentionMatter, DecisionOption};
use artel_core::task::{
    Effect, HarnessNote, ReadySignal, SessionOpening, TaskCommand, TaskCommandRefusal,
};
use artel_proto::{
    AttentionReason, Event, EventKind, MessageDelivery, ProviderFailure, StepMode, TaskOutcome,
};
use task_in_journal::{
    PROVIDER_FAILURE_TEXT, TASK_NUMBER, TaskInJournal, kinds, session_for,
    session_for_the_agent_of_the_step,
};

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false
"#;

const TWO_STEPS_OF_ONE_ROLE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "document"
instruction = "Опиши."
role = "implement"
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
const CANDIDATES: [&str; 2] = ["claude", "codex"];
const SECONDS_OF_A_LONG_TURN: i64 = 400;

fn task_on(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task
}

fn start_a_turn_of(task: &mut TaskInJournal, agent: &str) -> u64 {
    if matches!(task.effects()[..], [Effect::OpenSession(_)]) {
        task.open_session_for("implement", agent);
    }
    task.start_the_due_turn()
}

fn refuse_a_turn(task: &mut TaskInJournal) -> Vec<Event> {
    let turn = start_a_turn_of(task, "claude");
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[])
}

fn refuse_a_turn_with_candidates(task: &mut TaskInJournal, agent: &str) -> Vec<Event> {
    let turn = start_a_turn_of(task, agent);
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES)
}

fn task_with_a_lasting_outage() -> (TaskInJournal, u64) {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.let_time_pass(SECONDS_OF_A_LONG_TURN);
    let events = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);
    (task, events[1].sequence_number)
}

fn seconds_of_the_pause(event: &Event) -> Option<i64> {
    let (EventKind::TurnInterrupted { next_turn_at, .. }
    | EventKind::EngagementFailed { next_turn_at, .. }) = &event.occurrence.kind
    else {
        panic!("not a failure: {event:?}");
    };
    next_turn_at.map(|moment| moment.duration_since(event.occurrence.time).as_secs())
}

fn next_agent_of(event: &Event) -> Option<&str> {
    let EventKind::TurnInterrupted { next_agent, .. } = &event.occurrence.kind else {
        panic!("not an interruption: {event:?}");
    };
    next_agent.as_deref()
}

fn wait_out_the_pause(task: &mut TaskInJournal) -> Vec<Event> {
    let Effect::WaitForTheProvider { until } = task.only_effect() else {
        panic!("no pause: {:?}", task.effects());
    };
    let seconds = until.duration_since(task.now()).as_secs();
    task.let_time_pass(seconds)
}

fn where_to_keep_the_cursor() -> AgentQuestion {
    AgentQuestion {
        question: "Где хранить курсор?".to_owned(),
        options: vec!["В заголовке".to_owned(), "В теле".to_owned()],
        recommended: None,
        rationale: None,
    }
}

fn human_wait_seconds_after_abandoning(task: &mut TaskInJournal) -> u64 {
    let events = task.handle(TaskCommand::Abandon);
    let EventKind::TaskClosed {
        human_wait_milliseconds,
        ..
    } = events[0].occurrence.kind
    else {
        panic!("the task is not closed: {events:?}");
    };
    human_wait_milliseconds / 1_000
}

fn raised(reason: AttentionReason) -> EventKind {
    EventKind::AttentionRaised { reason }
}

fn closed_by_itself(raised: u64) -> EventKind {
    EventKind::AttentionResolved {
        raised,
        choice: None,
        text: None,
    }
}

fn reasons_of_open_items(task: &TaskInJournal) -> Vec<AttentionReason> {
    task.state()
        .attention_items()
        .iter()
        .map(|attention_item| attention_item.matter.reason())
        .collect()
}

#[test]
fn turn_is_repeated_after_pauses_that_grow_to_five_minutes_and_never_end() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);

    for expected_seconds in [30, 60, 120, 300, 300, 300] {
        let events = refuse_a_turn(&mut task);
        let end_of_the_pause = wait_out_the_pause(&mut task);

        assert_eq!(seconds_of_the_pause(&events[0]), Some(expected_seconds));
        assert_eq!(kinds(&end_of_the_pause), [EventKind::ProviderPauseEnded]);
        assert_eq!(task.effects(), [session_for("implement")]);
    }
}

#[test]
fn pause_does_not_end_before_its_time() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    refuse_a_turn(&mut task);

    let events_a_second_too_early = task.let_time_pass(29);
    let events_on_time = task.let_time_pass(1);

    assert_eq!(kinds(&events_a_second_too_early), []);
    assert_eq!(kinds(&events_on_time), [EventKind::ProviderPauseEnded]);
}

#[test]
fn human_is_called_at_the_first_failure_after_five_minutes_of_the_outage() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let first_turn = start_a_turn_of(&mut task, "claude");
    let outage_began_at = task.now();
    task.let_time_pass(180);

    let first_failure = task.refuse_the_turn(first_turn, ProviderFailure::ProviderUnavailable, &[]);
    wait_out_the_pause(&mut task);
    let second_turn = start_a_turn_of(&mut task, "claude");
    task.let_time_pass(180);
    let items_before_the_second_failure = reasons_of_open_items(&task);
    let second_failure =
        task.refuse_the_turn(second_turn, ProviderFailure::ProviderUnavailable, &[]);

    assert_eq!(first_failure.len(), 1);
    assert_eq!(items_before_the_second_failure, []);
    assert_eq!(
        kinds(&second_failure)[1..],
        [raised(AttentionReason::ProviderUnavailable)]
    );
    let AttentionMatter::ProviderUnavailable {
        agent,
        began_at,
        next_turn_at,
        last_failure: Some(last_failure),
    } = task.only_attention_item().matter
    else {
        panic!("no item about the provider: {:?}", task.state());
    };
    assert_eq!(agent.as_deref(), Some("claude"));
    assert_eq!(began_at, outage_began_at);
    assert_eq!(
        task.effects(),
        [Effect::WaitForTheProvider {
            until: next_turn_at.unwrap()
        }]
    );
    assert_eq!(task.body_text(&last_failure), PROVIDER_FAILURE_TEXT);
}

#[test]
fn outage_begins_with_the_last_tool_call_of_the_failed_turn() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.let_time_pass(SECONDS_OF_A_LONG_TURN);
    task.call_a_tool(turn);

    let events = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);

    assert_eq!(events.len(), 1);
    assert_eq!(reasons_of_open_items(&task), []);
}

#[test]
fn item_lives_through_the_repeated_turns_and_closes_with_the_first_tool_call() {
    let (mut task, raised_by) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    refuse_a_turn(&mut task);
    wait_out_the_pause(&mut task);
    let turn = start_a_turn_of(&mut task, "claude");
    let item_during_the_turn = task.only_attention_item().number;

    task.call_a_tool(turn);
    let last_event = task.events().pop().unwrap();
    let next_failure = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);

    assert_eq!(item_during_the_turn, raised_by);
    assert_eq!(last_event.occurrence.kind, closed_by_itself(raised_by));
    assert_eq!(seconds_of_the_pause(&next_failure[0]), Some(30));
}

#[test]
fn ended_turn_ends_the_outage() {
    let (mut task, raised_by) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    let turn = start_a_turn_of(&mut task, "claude");

    let events = task.end_turn(turn);

    assert_eq!(kinds(&events)[1], closed_by_itself(raised_by));
}

#[test]
fn retry_starts_a_turn_at_once_and_forgets_the_outage() {
    let (mut task, raised_by) = task_with_a_lasting_outage();

    task.answer(raised_by, DecisionOption::RETRY);
    let effects_after_the_answer = task.effects();
    let next_failure = refuse_a_turn(&mut task);

    assert_eq!(effects_after_the_answer, [session_for("implement")]);
    assert_eq!(next_failure.len(), 1);
    assert_eq!(seconds_of_the_pause(&next_failure[0]), Some(30));
}

#[test]
fn retry_during_a_repeated_turn_closes_the_item_and_leaves_the_turn_running() {
    let (mut task, raised_by) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    let turn = start_a_turn_of(&mut task, "claude");

    task.answer(raised_by, DecisionOption::RETRY);
    let effects_after_the_answer = task.effects();
    let items_after_the_answer = reasons_of_open_items(&task);
    let end = task.end_turn(turn);

    assert_eq!(effects_after_the_answer, []);
    assert_eq!(items_after_the_answer, []);
    assert_eq!(end[0].occurrence.step.as_deref(), Some("implement"));
}

#[test]
fn abandon_during_a_repeated_turn_closes_the_task_and_counts_its_time() {
    let (mut task, raised_by) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    start_a_turn_of(&mut task, "claude");
    task.let_time_pass(60);

    let events = task.answer(raised_by, DecisionOption::ABANDON);

    let EventKind::TaskClosed {
        outcome,
        agent_milliseconds,
        ..
    } = events.last().unwrap().occurrence.kind
    else {
        panic!("the task is not closed: {events:?}");
    };
    assert_eq!(outcome, TaskOutcome::Abandoned);
    assert_eq!(agent_milliseconds, (410 + 70) * 1_000);
}

#[test]
fn next_candidate_takes_a_step_that_nobody_worked_on_and_a_pause_follows_the_last_one() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);

    let refusal_of_the_first = refuse_a_turn_with_candidates(&mut task, "claude");
    let effects_after_the_first = task.effects();
    let refusal_of_the_last = refuse_a_turn_with_candidates(&mut task, "codex");
    wait_out_the_pause(&mut task);

    assert_eq!(next_agent_of(&refusal_of_the_first[0]), Some("codex"));
    assert_eq!(seconds_of_the_pause(&refusal_of_the_first[0]), None);
    assert_eq!(
        effects_after_the_first,
        [Effect::OpenSession(SessionOpening {
            role: "implement".to_owned(),
            agent_of_the_step: None,
            refused_agents: vec!["claude".to_owned()],
        })]
    );
    assert_eq!(next_agent_of(&refusal_of_the_last[0]), None);
    assert_eq!(seconds_of_the_pause(&refusal_of_the_last[0]), Some(30));
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn step_stays_with_the_agent_that_called_a_tool_or_ended_a_turn() {
    let mut after_a_tool_call = task_on(IMPLEMENT_WITH_A_GATE);
    let turn_with_a_tool_call = start_a_turn_of(&mut after_a_tool_call, "claude");
    after_a_tool_call.call_a_tool(turn_with_a_tool_call);
    let mut after_an_ended_turn = task_on(IMPLEMENT_WITH_A_GATE);
    let ended_turn = start_a_turn_of(&mut after_an_ended_turn, "claude");
    after_an_ended_turn.end_turn(ended_turn);
    after_an_ended_turn.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    let turn_after_the_ended_one = after_an_ended_turn.start_the_due_turn();

    for (mut task, turn) in [
        (after_a_tool_call, turn_with_a_tool_call),
        (after_an_ended_turn, turn_after_the_ended_one),
    ] {
        let events = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES);
        wait_out_the_pause(&mut task);

        assert_eq!(next_agent_of(&events[0]), None);
        assert_eq!(seconds_of_the_pause(&events[0]), Some(30));
        assert_eq!(
            task.effects(),
            [session_for_the_agent_of_the_step("implement", "claude")]
        );
    }
}

#[test]
fn stopped_turn_without_a_tool_call_does_not_tie_the_step_to_its_agent() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.queue_message(MessageDelivery::Now, "Сначала запусти тесты.");
    task.end_turn(turn);

    let events = refuse_a_turn_with_candidates(&mut task, "claude");

    assert_eq!(next_agent_of(&events[0]), Some("codex"));
}

#[test]
fn stand_in_that_cannot_be_engaged_is_followed_by_a_pause() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    refuse_a_turn_with_candidates(&mut task, "claude");

    let events = task.fail_to_engage("implement");
    wait_out_the_pause(&mut task);

    assert_eq!(events.len(), 1);
    assert_eq!(seconds_of_the_pause(&events[0]), Some(30));
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn agent_of_the_step_that_cannot_be_engaged_again_is_shown_to_the_human() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.call_a_tool(turn);
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES);
    wait_out_the_pause(&mut task);

    let events = task.fail_to_engage("implement");

    assert_eq!(seconds_of_the_pause(&events[0]), None);
    assert_eq!(
        reasons_of_open_items(&task),
        [AttentionReason::NoAgentEngaged]
    );
}

#[test]
fn step_whose_agent_was_replaced_by_the_human_is_free_for_the_next_candidate() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.call_a_tool(turn);
    task.interrupt_turn(turn, CONNECTION_LOST);
    let turn_of_another_agent = start_a_turn_of(&mut task, "codex");

    let events = task.refuse_the_turn(
        turn_of_another_agent,
        ProviderFailure::ProviderUnavailable,
        &["codex", "gemini"],
    );

    assert_eq!(next_agent_of(&events[0]), Some("gemini"));
}

#[test]
fn agents_are_not_engaged_in_a_loop_while_a_message_waits() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES);
    task.fail_to_engage("implement");
    let effects_after_the_stand_in = task.effects();

    task.fail_to_engage("implement");

    assert_eq!(effects_after_the_stand_in, [session_for("implement")]);
    assert_eq!(
        reasons_of_open_items(&task),
        [AttentionReason::NoAgentEngaged]
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn next_step_chooses_its_agent_anew_after_a_stand_in() {
    let mut task = task_on(TWO_STEPS_OF_ONE_ROLE);
    refuse_a_turn_with_candidates(&mut task, "claude");
    let turn = start_a_turn_of(&mut task, "codex");
    task.call_a_tool(turn);
    task.interrupt_turn(turn, CONNECTION_LOST);
    let effects_after_the_crash = task.effects();
    task.open_session_for("implement", "codex");

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        effects_after_the_crash,
        [session_for_the_agent_of_the_step("implement", "codex")]
    );
    assert_eq!(task.state().current_step().unwrap().id, "document");
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn next_step_keeps_the_session_of_the_first_candidate() {
    let mut task = task_on(TWO_STEPS_OF_ONE_ROLE);
    task.open_session_for("implement", "claude");

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(task.state().current_step().unwrap().id, "document");
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn turn_of_a_dialog_is_not_repeated_and_its_first_failure_calls_the_human() {
    let mut task = task_on(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");

    let events = refuse_a_turn_with_candidates(&mut task, "claude");
    let effects_after_the_failure = task.effects();
    task.answer(events[1].sequence_number, DecisionOption::RETRY);

    assert_eq!(
        kinds(&events),
        [
            EventKind::TurnInterrupted {
                failure: Some(ProviderFailure::ProviderUnavailable),
                next_agent: None,
                next_turn_at: None,
            },
            raised(AttentionReason::ProviderUnavailable),
        ]
    );
    assert_eq!(effects_after_the_failure, []);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn message_starts_the_next_turn_of_a_dialog() {
    let mut task = task_on(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    refuse_a_turn(&mut task);

    task.queue_message(MessageDelivery::AfterTurn, "Попробуй ещё раз.");

    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn switch_to_a_dialog_ends_the_pause_and_the_switch_back_gives_a_turn() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    refuse_a_turn(&mut task);

    let switch_to_a_dialog = task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    let events_of_the_time_that_passed = task.let_time_pass(60);
    let effects_of_the_dialog = task.effects();
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Auto,
    });

    assert_eq!(
        kinds(&switch_to_a_dialog)[1..],
        [raised(AttentionReason::ProviderUnavailable)]
    );
    assert_eq!(kinds(&events_of_the_time_that_passed), []);
    assert_eq!(effects_of_the_dialog, []);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn switch_to_a_dialog_before_the_stand_in_is_engaged_calls_the_human() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    refuse_a_turn_with_candidates(&mut task, "claude");

    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });

    assert_eq!(task.effects(), []);
    assert_eq!(
        reasons_of_open_items(&task),
        [AttentionReason::ProviderUnavailable]
    );
}

#[test]
fn message_during_a_pause_starts_a_turn_at_once_and_its_removal_brings_the_pause_back() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    refuse_a_turn(&mut task);
    let pause = task.effects();

    let message = task.queue_message(MessageDelivery::AfterTurn, "Попробуй ещё раз.");
    let effects_with_the_message = task.effects();
    task.handle(TaskCommand::RemoveMessage { message });

    assert_eq!(effects_with_the_message, [session_for("implement")]);
    assert_eq!(task.effects(), pause);
}

#[test]
fn prompt_does_not_grow_with_the_repeated_turns() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let first_turn = start_a_turn_of(&mut task, "claude");
    task.queue_message(MessageDelivery::AfterTurn, "Сначала запусти тесты.");
    task.end_turn(first_turn);

    refuse_a_turn(&mut task);
    wait_out_the_pause(&mut task);
    task.open_session_for("implement", "claude");
    let prompt_after_one_failure = task.due_prompt();
    for _ in 1..=9 {
        refuse_a_turn(&mut task);
        wait_out_the_pause(&mut task);
    }
    task.open_session_for("implement", "claude");

    assert!(matches!(
        prompt_after_one_failure.notes[..],
        [
            HarnessNote::Interruption { .. },
            HarnessNote::WordsOfTheInterruptedTurn { .. },
        ]
    ));
    assert_eq!(task.due_prompt(), prompt_after_one_failure);
}

#[test]
fn stop_signal_and_timeout_win_over_the_failure_of_the_provider() {
    for command_of_the_running_turn in [
        TaskCommand::Stop,
        TaskCommand::SignalReady(ReadySignal::FromAgent { turn: 1 }),
        TaskCommand::SignalReady(ReadySignal::FromHuman),
        TaskCommand::RecordTurnTimedOut { turn: 1 },
    ] {
        let mut task = task_on(IMPLEMENT_WITH_A_GATE);
        let turn = start_a_turn_of(&mut task, "claude");
        task.handle(command_of_the_running_turn);

        let events = task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES);

        assert_eq!(next_agent_of(&events[0]), None);
        assert_eq!(seconds_of_the_pause(&events[0]), None);
        assert!(!matches!(
            task.effects()[..],
            [Effect::WaitForTheProvider { .. } | Effect::OpenSession(_)]
        ));
    }
}

#[test]
fn pause_has_no_turn_to_stop_and_takes_the_ready_signal_of_the_human() {
    let (mut task, raised_by) = task_with_a_lasting_outage();

    let stop = task.try_handle(TaskCommand::Stop);
    let ready = task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(
        stop.unwrap_err(),
        TaskCommandRefusal::NothingToStop { task: TASK_NUMBER }
    );
    assert_eq!(kinds(&ready)[1..], [closed_by_itself(raised_by)]);
    assert!(matches!(task.only_effect(), Effect::RunGate { .. }));
}

#[test]
fn timeout_of_a_repeated_turn_leaves_one_item() {
    let (mut task, _) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    let turn = start_a_turn_of(&mut task, "claude");
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    task.end_turn(turn);
    let items_after_the_timeout = reasons_of_open_items(&task);
    let raised_by = task.only_attention_item().number;
    task.answer(raised_by, DecisionOption::RETRY);

    assert_eq!(items_after_the_timeout, [AttentionReason::TurnTimedOut]);
    assert_eq!(reasons_of_open_items(&task), []);
}

#[test]
fn failures_of_the_provider_leave_the_count_of_other_failures_as_it_was() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    for _ in 1..=2 {
        let turn = start_a_turn_of(&mut task, "claude");
        task.interrupt_turn(turn, CONNECTION_LOST);
    }

    for _ in 1..=3 {
        refuse_a_turn(&mut task);
        wait_out_the_pause(&mut task);
    }
    let items_after_the_outage = reasons_of_open_items(&task);
    let turn = start_a_turn_of(&mut task, "claude");
    task.interrupt_turn(turn, CONNECTION_LOST);

    assert_eq!(items_after_the_outage, []);
    assert!(matches!(
        task.only_attention_item().matter,
        AttentionMatter::TurnsKeepFailing {
            failed_turns_in_a_row: 3,
            ..
        }
    ));
}

#[test]
fn question_asked_before_the_failure_keeps_the_turn_for_its_answer() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &CANDIDATES);

    wait_out_the_pause(&mut task);
    let effects_before_the_answer = task.effects();
    task.answer(asked[1].sequence_number, "1");

    assert_eq!(effects_before_the_answer, []);
    assert_eq!(
        task.effects(),
        [session_for_the_agent_of_the_step("implement", "claude")]
    );
}

#[test]
fn outage_that_the_harness_waits_out_itself_is_not_time_of_waiting_for_the_human() {
    let (mut task, _) = task_with_a_lasting_outage();
    wait_out_the_pause(&mut task);
    refuse_a_turn(&mut task);
    wait_out_the_pause(&mut task);

    assert_eq!(
        reasons_of_open_items(&task),
        [AttentionReason::ProviderUnavailable]
    );
    assert_eq!(human_wait_seconds_after_abandoning(&mut task), 0);
}

#[test]
fn outage_in_a_dialog_is_time_of_waiting_for_the_human_until_the_human_writes() {
    let mut task = task_on(DIALOG_PLAN);
    task.queue_message(MessageDelivery::AfterTurn, "Начни с журнала.");
    refuse_a_turn(&mut task);
    task.let_time_pass(60);
    task.queue_message(MessageDelivery::AfterTurn, "Попробуй ещё раз.");
    start_a_turn_of(&mut task, "claude");
    task.let_time_pass(300);

    assert_eq!(human_wait_seconds_after_abandoning(&mut task), 60 + 10);
}

#[test]
fn switch_of_the_mode_during_an_outage_starts_and_ends_the_waiting_for_the_human() {
    let (mut task, _) = task_with_a_lasting_outage();
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    task.let_time_pass(60);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Auto,
    });
    refuse_a_turn(&mut task);
    task.let_time_pass(20);

    assert_eq!(human_wait_seconds_after_abandoning(&mut task), 60 + 10);
}

#[test]
fn question_that_is_open_during_an_outage_is_time_of_waiting_for_the_human() {
    let mut task = task_on(IMPLEMENT_WITH_A_GATE);
    let turn = start_a_turn_of(&mut task, "claude");
    let asked = task.handle(TaskCommand::AskHuman {
        turn,
        question: where_to_keep_the_cursor(),
    });
    task.let_time_pass(SECONDS_OF_A_LONG_TURN);
    task.refuse_the_turn(turn, ProviderFailure::ProviderUnavailable, &[]);
    let items_during_the_outage = reasons_of_open_items(&task);
    task.answer(asked[1].sequence_number, "1");
    task.let_time_pass(20);

    assert_eq!(
        items_during_the_outage,
        [
            AttentionReason::AgentQuestion,
            AttentionReason::ProviderUnavailable
        ]
    );
    assert_eq!(human_wait_seconds_after_abandoning(&mut task), 400 + 20);
}
