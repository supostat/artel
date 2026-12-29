mod task_in_journal;

use artel_core::task::{Effect, ReadySignal, StartOfWork, TaskCommand};
use artel_proto::{
    AttentionReason, CheckKind, Event, EventKind, MessageDelivery, Occurrence, StepMode,
    TaskOutcome,
};
use task_in_journal::{DemoProject, TASK_NUMBER, TaskInJournal, kinds, plain_interruption_of};

const QUICK_CHECK_OF_THE_PROJECT: &str = "[gate]\nquick = [\"make lint\", \"make types\"]\n";

const IMPLEMENT_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 2
"#;

const DIALOG_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
mode = "dialog"
gate = ["make test"]
base_gate = false
"#;

const IMPLEMENT_THEN_DESCRIBE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "describe"
instruction = "Опиши."
"#;

const RED_LINT: &str = "The quick check after the previous turn failed.\n\n\
                        `make lint` exited with code 1.\n\n\
                        The end of its output:\n\
                        unused import\n\n\
                        Fix the cause as you go on with the step.";

const REMINDER: &str = "The turn ended without a ready signal. If the step is done, call \
                        `step_done`. If you cannot go on, call `blocked` with the reason. \
                        Otherwise continue the step.";

fn task_with_an_open_session(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_in_a_turn(template: &str) -> (TaskInJournal, u64) {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, template);
    if task.state().current_mode() == Some(StepMode::Dialog) {
        task.queue_message(MessageDelivery::AfterTurn, "Начинай");
    }
    let turn = task.start_the_due_turn();
    (task, turn)
}

fn task_in_a_quick_check(template: &str) -> TaskInJournal {
    let (mut task, turn) = task_in_a_turn(template);
    task.end_turn(turn);
    task
}

fn quick_check_after(turn: u64) -> Effect {
    Effect::RunQuickCheck {
        step: "implement".to_owned(),
        turn,
        commands: vec!["make lint".to_owned(), "make types".to_owned()],
    }
}

fn raised(reason: AttentionReason) -> EventKind {
    EventKind::AttentionRaised { reason }
}

fn finished(passed: bool) -> EventKind {
    EventKind::CheckFinished {
        check: CheckKind::Quick,
        passed,
    }
}

const CANCELLED: EventKind = EventKind::CheckCancelled {
    check: CheckKind::Quick,
};

fn quick_checks_in_the_created_task(project_config: &str, template: &str) -> Vec<Vec<String>> {
    task_with_an_open_session(project_config, template)
        .state()
        .steps()
        .iter()
        .map(|step| step.quick.clone())
        .collect()
}

#[test]
fn list_of_the_step_replaces_the_list_of_the_project_and_an_empty_one_turns_the_check_off() {
    let template = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "describe"
instruction = "Опиши."
quick = ["make docs"]

[[step]]
id = "publish"
instruction = "Опубликуй."
quick = []
"#;

    let quick_checks = quick_checks_in_the_created_task(QUICK_CHECK_OF_THE_PROJECT, template);

    assert_eq!(
        quick_checks,
        [
            vec!["make lint".to_owned(), "make types".to_owned()],
            vec!["make docs".to_owned()],
            Vec::new(),
        ]
    );
}

#[test]
fn turn_the_agent_ended_is_followed_by_the_quick_check() {
    let (mut task, turn) = task_in_a_turn(IMPLEMENT_WITH_A_GATE);

    let events = task.end_turn(turn);

    assert_eq!(events.len(), 1);
    assert_eq!(task.only_effect(), quick_check_after(1));
    assert!(task.state().attention_items().is_empty());
}

#[test]
fn step_without_a_quick_check_goes_on_right_after_the_turn() {
    let mut task = task_with_an_open_session("", IMPLEMENT_WITH_A_GATE);
    let turn = task.start_the_due_turn();

    let events = task.end_turn(turn);

    assert_eq!(
        kinds(&events)[1..],
        [raised(AttentionReason::NoReadySignal)]
    );
}

#[test]
fn ready_signal_goes_straight_to_the_gate() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_WITH_A_GATE);

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(matches!(task.only_effect(), Effect::RunGate { .. }));
}

#[test]
fn ready_signal_on_a_step_without_a_gate_waits_for_the_quick_check() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_THEN_DESCRIBE);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(task.only_effect(), quick_check_after(1));
    let events = task.finish_the_quick_check(true);

    assert_eq!(
        kinds(&events),
        [
            finished(true),
            EventKind::StepPassed,
            EventKind::StepEntered
        ]
    );
}

#[test]
fn ready_signal_that_a_waiting_message_drops_is_followed_by_the_quick_check() {
    let (mut task, turn) = task_in_a_turn(IMPLEMENT_WITH_A_GATE);
    task.queue_message(MessageDelivery::AfterTurn, "Добавь тест");
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    task.end_turn(turn);

    assert_eq!(task.only_effect(), quick_check_after(1));
    task.finish_the_quick_check(true);
    let text = task.render(&task.due_prompt());
    assert!(text.contains("the signal is dropped"), "{text}");
    assert!(text.ends_with("Добавь тест"), "{text}");
}

#[test]
fn stopped_turn_is_not_checked() {
    let (mut task, turn) = task_in_a_turn(IMPLEMENT_WITH_A_GATE);
    task.handle(TaskCommand::Stop);

    task.end_turn(turn);

    assert_eq!(task.effects(), []);
}

#[test]
fn turn_over_its_time_limit_is_not_checked() {
    let (mut task, turn) = task_in_a_turn(IMPLEMENT_WITH_A_GATE);
    task.handle(TaskCommand::RecordTurnTimedOut { turn });

    let events = task.end_turn(turn);

    assert_eq!(kinds(&events)[1..], [raised(AttentionReason::TurnTimedOut)]);
    assert_eq!(task.effects(), []);
}

#[test]
fn interrupted_turn_is_not_checked() {
    let (mut task, turn) = task_in_a_turn(DIALOG_WITH_A_GATE);

    task.handle(plain_interruption_of(turn));

    assert_eq!(task.effects(), []);
}

#[test]
fn red_quick_check_goes_to_the_agent_with_the_reminder_and_no_circle_follows() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_WITH_A_GATE);
    task.connect_tools();
    let first_turn = task.start_the_due_turn();
    task.end_turn(first_turn);
    task.fail_the_quick_check_on("make lint", "unused import\n");
    task.finish_the_quick_check(false);

    assert_eq!(
        task.render(&task.due_prompt()),
        format!("{RED_LINT}\n\n{REMINDER}")
    );
    let second_turn = task.start_the_due_turn();
    task.end_turn(second_turn);
    task.fail_the_quick_check_on("make lint", "unused import\n");
    let events = task.finish_the_quick_check(false);

    assert_eq!(
        kinds(&events),
        [finished(false), raised(AttentionReason::NoReadySignal)]
    );
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attempt(), Some(1));
}

#[test]
fn red_quick_check_of_a_dialog_starts_no_turn_and_goes_with_the_next_message() {
    let mut task = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    task.fail_the_quick_check_on("make lint", "unused import\n");

    let events = task.finish_the_quick_check(false);

    assert_eq!(kinds(&events), [finished(false)]);
    assert_eq!(task.effects(), []);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай");
    assert_eq!(
        task.render(&task.due_prompt()),
        format!("{RED_LINT}\n\nПродолжай")
    );
}

#[test]
fn agent_gets_every_red_command_and_only_with_one_turn() {
    let mut task = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    task.fail_the_quick_check_on("make lint", "unused import\n");
    task.fail_the_quick_check_on("make types", "mismatched types\n");
    task.finish_the_quick_check(false);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай");

    assert_eq!(
        task.render(&task.due_prompt()),
        "The quick check after the previous turn failed.\n\n\
         `make lint` exited with code 1.\n\n\
         The end of its output:\n\
         unused import\n\n\
         `make types` exited with code 1.\n\n\
         The end of its output:\n\
         mismatched types\n\n\
         Fix the cause as you go on with the step.\n\n\
         Продолжай"
    );
    let second_turn = task.start_the_due_turn();
    task.end_turn(second_turn);
    task.finish_the_quick_check(true);
    task.queue_message(MessageDelivery::AfterTurn, "Дальше");
    assert_eq!(task.render(&task.due_prompt()), "Дальше");
}

#[test]
fn red_quick_check_goes_with_the_first_turn_of_the_next_step() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_THEN_DESCRIBE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_quick_check_on("make lint", "unused import\n");

    task.finish_the_quick_check(false);

    assert_eq!(task.state().current_step().unwrap().id, "describe");
    let text = task.render(&task.due_prompt());
    assert!(text.starts_with(RED_LINT), "{text}");
    assert!(text.ends_with("Опиши."), "{text}");
}

#[test]
fn red_quick_check_is_repeated_after_an_interrupted_turn() {
    let mut task = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    task.fail_the_quick_check_on("make lint", "unused import\n");
    task.finish_the_quick_check(false);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай");
    let second_turn = task.start_the_due_turn();

    task.handle(plain_interruption_of(second_turn));
    task.queue_message(MessageDelivery::AfterTurn, "Ещё раз");
    task.open_session_for("implement", "claude");

    let text = task.render(&task.due_prompt());
    assert_eq!(text.matches(RED_LINT).count(), 1, "{text}");
}

#[test]
fn command_over_the_time_limit_is_not_shown_to_the_agent_as_red() {
    let mut task = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    task.fail_the_quick_check_on("make lint", "unused import\n");
    let turn = task.turn_of_the_due_quick_check();
    task.handle_with_output(
        TaskCommand::RecordQuickCheckCommand {
            turn,
            command: "make types".to_owned(),
            exit_code: None,
            timed_out: true,
            duration_milliseconds: 60_000,
        },
        "checking types\n",
    );
    task.finish_the_quick_check(false);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай");

    assert_eq!(
        task.render(&task.due_prompt()),
        format!("{RED_LINT}\n\nПродолжай")
    );
}

#[test]
fn stop_ends_the_quick_check_without_a_result_and_the_step_stands() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_WITH_A_GATE);
    task.connect_tools();
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    task.fail_the_quick_check_on("make lint", "unused import\n");

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(kinds(&events), [CANCELLED]);
    assert_eq!(events[0].occurrence.turn, Some(1));
    assert_eq!(events[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(task.effects(), []);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай");
    assert_eq!(task.render(&task.due_prompt()), "Продолжай");
}

#[test]
fn stop_during_the_quick_check_drops_the_ready_signal() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_THEN_DESCRIBE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(kinds(&events), [CANCELLED]);
    assert_eq!(task.state().current_step().unwrap().id, "implement");
    let events = task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    assert_eq!(
        kinds(&events)[1..],
        [EventKind::StepPassed, EventKind::StepEntered]
    );
}

#[test]
fn stop_during_the_quick_check_keeps_the_reason_the_agent_is_blocked_for() {
    let (mut task, turn) = task_in_a_turn(IMPLEMENT_WITH_A_GATE);
    task.handle(TaskCommand::ReportBlocked {
        turn,
        reason: "нет доступа".to_owned(),
    });
    task.end_turn(turn);

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&events),
        [CANCELLED, raised(AttentionReason::Blocked)]
    );
}

#[test]
fn ordinary_message_waits_for_the_end_of_the_quick_check() {
    let mut task = task_in_a_quick_check(IMPLEMENT_WITH_A_GATE);

    task.queue_message(MessageDelivery::AfterTurn, "Добавь тест");

    assert_eq!(task.only_effect(), quick_check_after(1));
    task.finish_the_quick_check(true);
    assert_eq!(task.render(&task.due_prompt()), "Добавь тест");
}

#[test]
fn message_for_now_ends_the_quick_check_and_starts_a_turn() {
    let mut task = task_in_a_quick_check(IMPLEMENT_WITH_A_GATE);
    task.fail_the_quick_check_on("make lint", "unused import\n");

    let events = task.handle_with_output(
        TaskCommand::QueueMessage {
            delivery: MessageDelivery::Now,
        },
        "Останься на этом шаге",
    );

    assert_eq!(kinds(&events)[1..], [CANCELLED]);
    assert_eq!(task.render(&task.due_prompt()), "Останься на этом шаге");
}

#[test]
fn ready_signal_of_the_human_during_the_quick_check_starts_the_gate_after_it() {
    let mut task = task_in_a_quick_check(IMPLEMENT_WITH_A_GATE);

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(task.only_effect(), quick_check_after(1));
    task.finish_the_quick_check(true);
    assert!(matches!(task.only_effect(), Effect::RunGate { .. }));
}

#[test]
fn mode_at_the_end_of_the_quick_check_decides_who_moves_next() {
    let mut turned_into_a_dialog = task_in_a_quick_check(IMPLEMENT_WITH_A_GATE);
    turned_into_a_dialog.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    let mut turned_into_auto = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    turned_into_auto.handle(TaskCommand::SwitchMode {
        mode: StepMode::Auto,
    });

    assert_eq!(turned_into_a_dialog.only_effect(), quick_check_after(1));
    assert_eq!(turned_into_auto.only_effect(), quick_check_after(1));
    let events_of_the_dialog = turned_into_a_dialog.finish_the_quick_check(true);
    let events_of_auto = turned_into_auto.finish_the_quick_check(true);

    assert_eq!(kinds(&events_of_the_dialog), [finished(true)]);
    assert_eq!(
        kinds(&events_of_auto),
        [finished(true), raised(AttentionReason::NoReadySignal)]
    );
}

#[test]
fn quick_check_starts_over_after_a_restart_and_the_reminder_still_follows() {
    let mut task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_WITH_A_GATE);
    task.connect_tools();
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    task.fail_the_quick_check_on("make lint", "unused import\n");

    task.restart_the_daemon();

    assert_eq!(task.only_effect(), quick_check_after(1));
    task.fail_the_quick_check_on("make lint", "unused import\n");
    task.finish_the_quick_check(false);
    task.open_session_for("implement", "claude");
    assert_eq!(
        task.render(&task.due_prompt()),
        format!("{RED_LINT}\n\n{REMINDER}")
    );
}

#[test]
fn late_result_of_a_stopped_quick_check_is_written_without_a_step_and_moves_nothing() {
    let mut task = task_in_a_quick_check(DIALOG_WITH_A_GATE);
    task.handle(TaskCommand::Stop);
    let state_after_the_stop = task.state().clone();

    let events = task.handle(TaskCommand::RecordQuickCheckFinished {
        turn: 1,
        passed: false,
    });

    assert_eq!(kinds(&events), [finished(false)]);
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(events[0].occurrence.turn, Some(1));
    assert_eq!(task.state(), &state_after_the_stop);
}

#[test]
fn task_abandoned_during_the_quick_check_closes_at_once() {
    let mut task = task_in_a_quick_check(IMPLEMENT_WITH_A_GATE);

    task.handle(TaskCommand::Abandon);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn task_from_an_earlier_journal_goes_on_without_a_quick_check() {
    let task = task_with_an_open_session(QUICK_CHECK_OF_THE_PROJECT, IMPLEMENT_WITH_A_GATE);
    let mut events: Vec<Event> = task.events();
    let mut written_by_an_earlier_daemon = serde_json::to_value(&events[0]).unwrap();
    written_by_an_earlier_daemon["steps"][0]
        .as_object_mut()
        .unwrap()
        .remove("quick")
        .unwrap();
    events[0] = serde_json::from_value(written_by_an_earlier_daemon).unwrap();
    let mut state = artel_core::task::TaskState::fold(TASK_NUMBER, &events).unwrap();

    for (kind, sequence_number) in [
        EventKind::TurnStarted,
        EventKind::TurnEnded {
            stop_reason: "end_turn".to_owned(),
        },
    ]
    .into_iter()
    .zip(100..)
    {
        let occurrence = Occurrence {
            task: Some(TASK_NUMBER),
            step: Some("implement".to_owned()),
            turn: Some(1),
            ..Occurrence::new(task.now(), kind)
        };
        state.apply(&Event::new(sequence_number, "demo", occurrence, None));
    }

    assert_eq!(state.pending_effects(), []);
    let consequences: Vec<EventKind> = state
        .consequences(task.now(), StartOfWork::Allowed)
        .into_iter()
        .map(|occurrence| occurrence.kind)
        .collect();
    assert_eq!(consequences, [raised(AttentionReason::NoReadySignal)]);
}
