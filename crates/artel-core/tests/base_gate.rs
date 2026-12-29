mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption};
use artel_core::task::{Effect, FailedCommand, TaskCommand, TaskCommandRefusal, TaskState};
use artel_proto::{
    AttentionReason, CheckKind, CopyScript, Event, EventKind, MessageDelivery, Occurrence,
    TaskOutcome,
};
use serde_json::json;
use task_in_journal::{TASK_NUMBER, TaskInJournal, kinds, session_for};

const THREE_STEPS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make build", "make test"]

[[step]]
id = "document"
instruction = "Опиши."
gate = ["make docs", "make test", "make api"]
base_gate = false

[[step]]
id = "release"
instruction = "Подготовь выпуск."
gate = ["make lint", "make build", "make api"]
"#;

const STEPS_WITHOUT_COMMANDS_FOR_THE_BASE_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "document"
instruction = "Опиши."
gate = ["make docs"]
base_gate = false
"#;

fn commands(commands: &[&str]) -> Vec<String> {
    commands
        .iter()
        .map(|command| (*command).to_owned())
        .collect()
}

fn base_gate_of_three_steps() -> Effect {
    Effect::RunBaseGate {
        commands: commands(&["make build", "make test", "make lint", "make api"]),
    }
}

fn task_at_its_base_gate() -> TaskInJournal {
    let mut task = TaskInJournal::created_from(THREE_STEPS);
    task.prepare_the_copy();
    task
}

fn finish_command(
    task: &mut TaskInJournal,
    command: &str,
    exit_code: Option<i32>,
    timed_out: bool,
    output: &str,
) -> Vec<Event> {
    task.handle_with_output(
        TaskCommand::RecordBaseGateCommand {
            command: command.to_owned(),
            exit_code,
            timed_out,
            duration_milliseconds: 1_500,
        },
        output,
    )
}

fn finish_the_base_gate(task: &mut TaskInJournal, passed: bool) -> Vec<Event> {
    task.handle(TaskCommand::RecordBaseGateFinished { passed })
}

fn task_with_a_red_base_gate() -> TaskInJournal {
    let mut task = task_at_its_base_gate();
    finish_command(&mut task, "make build", Some(0), false, "built");
    finish_command(&mut task, "make test", Some(2), false, "login is broken");
    finish_command(&mut task, "make lint", None, true, "still linting");
    finish_command(&mut task, "make api", Some(0), false, "same");
    finish_the_base_gate(&mut task, false);
    task
}

fn red_commands_of(item: AttentionItem) -> Vec<FailedCommand> {
    let AttentionMatter::BaseGateRed { red_commands, .. } = item.matter else {
        panic!("not a red base gate: {item:?}");
    };
    red_commands
}

fn names_of_the_red_commands(task: &TaskInJournal) -> Vec<String> {
    red_commands_of(task.only_attention_item())
        .into_iter()
        .map(|red_command| red_command.command)
        .collect()
}

fn finished(passed: bool) -> EventKind {
    EventKind::CheckFinished {
        check: CheckKind::BaseGate,
        passed,
    }
}

#[test]
fn commands_of_every_step_are_fixed_at_the_creation_once_each_and_in_order() {
    let task = TaskInJournal::created_from(THREE_STEPS);

    let created = serde_json::to_value(&task.events()[0]).unwrap();

    assert_eq!(
        created["base_gate"],
        json!(["make build", "make test", "make lint", "make api"])
    );
}

#[test]
fn base_gate_runs_after_setup_and_before_an_agent_is_engaged() {
    let mut task = TaskInJournal::created_from(THREE_STEPS);
    let before_the_setup = task.effects();
    task.prepare_the_copy();
    let after_the_setup = task.effects();

    let recorded = finish_the_base_gate(&mut task, true);

    assert_eq!(before_the_setup, [Effect::PrepareCopy]);
    assert_eq!(after_the_setup, [base_gate_of_three_steps()]);
    assert_eq!(kinds(&recorded), [finished(true)]);
    assert_eq!(recorded[0].occurrence.turn, None);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn green_base_gate_runs_once_for_the_whole_task() {
    let mut task = task_at_its_base_gate();
    finish_the_base_gate(&mut task, true);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    task.restart_the_daemon();

    assert_eq!(task.state().current_step().unwrap().id, "document");
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn step_outside_the_base_gate_still_runs_its_whole_gate_at_its_end() {
    let mut task = task_at_its_base_gate();
    finish_the_base_gate(&mut task, true);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        task.only_effect(),
        Effect::RunGate {
            step: "document".to_owned(),
            attempt: 1,
            commands: commands(&["make docs", "make test", "make api"]),
        }
    );
}

#[test]
fn task_without_commands_for_the_base_gate_starts_right_after_setup() {
    let mut task = TaskInJournal::created_from(STEPS_WITHOUT_COMMANDS_FOR_THE_BASE_GATE);

    task.prepare_the_copy();

    let created = serde_json::to_value(&task.events()[0]).unwrap();
    assert_eq!(created.get("base_gate"), None);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn task_from_an_earlier_journal_goes_on_without_a_base_gate() {
    let task = task_at_its_base_gate();
    let mut events = task.events();
    let mut written_by_an_earlier_daemon = serde_json::to_value(&events[0]).unwrap();
    written_by_an_earlier_daemon
        .as_object_mut()
        .unwrap()
        .remove("base_gate")
        .unwrap();
    events[0] = serde_json::from_value(written_by_an_earlier_daemon).unwrap();

    let state = TaskState::fold(TASK_NUMBER, &events).unwrap();

    assert_eq!(state.pending_effects(), [session_for("implement")]);
}

#[test]
fn red_base_gate_shows_every_red_command_and_starts_nothing() {
    let mut task = task_at_its_base_gate();
    finish_command(&mut task, "make build", Some(0), false, "built");
    let events_of_the_first_red_command =
        finish_command(&mut task, "make test", Some(2), false, "login is broken");
    let effects_after_the_first_red_command = task.effects();
    finish_command(&mut task, "make lint", None, true, "still linting");
    finish_command(&mut task, "make api", Some(0), false, "same");

    let recorded = finish_the_base_gate(&mut task, false);

    assert_eq!(events_of_the_first_red_command.len(), 1);
    assert_eq!(
        effects_after_the_first_red_command,
        [base_gate_of_three_steps()]
    );
    assert_eq!(
        kinds(&recorded),
        [
            finished(false),
            EventKind::AttentionRaised {
                reason: AttentionReason::BaseGateRed
            }
        ]
    );
    assert_eq!(task.effects(), []);
    let shown: Vec<(String, String)> = red_commands_of(task.only_attention_item())
        .into_iter()
        .map(|red_command| {
            (
                red_command.command,
                task.body_text(&red_command.output.unwrap()),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("make test".to_owned(), "login is broken".to_owned()),
            ("make lint".to_owned(), "still linting".to_owned())
        ]
    );
}

#[test]
fn question_names_the_failures_and_offers_three_answers() {
    let item = task_with_a_red_base_gate().only_attention_item();

    let decision_point = item.matter.decision_point().unwrap();

    assert_eq!(item.matter.reason(), AttentionReason::BaseGateRed);
    assert_eq!(
        decision_point.question,
        "The gate is red before the work starts: `make test` exited with code 2; \
         `make lint` was stopped because it ran longer than its time limit. \
         Start the work anyway, check again or abandon the task?"
    );
    let options: Vec<&str> = decision_point
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(
        options,
        [
            DecisionOption::CONTINUE,
            DecisionOption::RETRY,
            DecisionOption::ABANDON
        ]
    );
}

#[test]
fn continue_starts_the_work_with_the_red_gate() {
    let mut task = task_with_a_red_base_gate();
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::CONTINUE);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn retry_runs_every_command_again_and_forgets_the_earlier_red_ones() {
    let mut task = task_with_a_red_base_gate();
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::RETRY);
    let effects_after_the_answer = task.effects();
    let items_after_the_answer = task.state().attention_items();
    finish_command(&mut task, "make lint", Some(1), false, "unused import");
    finish_the_base_gate(&mut task, false);

    assert_eq!(effects_after_the_answer, [base_gate_of_three_steps()]);
    assert_eq!(items_after_the_answer, []);
    assert_eq!(names_of_the_red_commands(&task), ["make lint"]);
}

#[test]
fn abandon_closes_the_task_and_folds_its_copy() {
    let mut task = task_with_a_red_base_gate();
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn red_base_gate_takes_only_its_own_answers() {
    let mut task = task_with_a_red_base_gate();
    let attention = task.only_attention_item().number;

    let another_option = task.try_handle(TaskCommand::AnswerAttention {
        attention,
        answer: AttentionAnswer::option(DecisionOption::ACCEPT),
    });
    let words = task.try_handle(TaskCommand::AnswerAttention {
        attention,
        answer: AttentionAnswer::Text("Начинай".to_owned()),
    });

    assert_eq!(
        another_option,
        Err(TaskCommandRefusal::NoSuchOption {
            task: TASK_NUMBER,
            attention,
            option: DecisionOption::ACCEPT.to_owned(),
        })
    );
    assert_eq!(
        words,
        Err(TaskCommandRefusal::AnswerNotAccepted {
            task: TASK_NUMBER,
            attention,
        })
    );
}

#[test]
fn stop_skips_the_base_gate_and_the_work_starts() {
    let mut task = task_at_its_base_gate();
    finish_command(&mut task, "make build", Some(1), false, "broken");

    let recorded = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&recorded),
        [EventKind::CheckCancelled {
            check: CheckKind::BaseGate
        }]
    );
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn there_is_nothing_to_stop_before_the_base_gate_and_after_its_red_result() {
    let mut before_the_setup = TaskInJournal::created_from(THREE_STEPS);
    let mut after_the_red_result = task_with_a_red_base_gate();

    for task in [&mut before_the_setup, &mut after_the_red_result] {
        assert_eq!(
            task.try_handle(TaskCommand::Stop),
            Err(TaskCommandRefusal::NothingToStop { task: TASK_NUMBER })
        );
    }
}

#[test]
fn messages_wait_for_the_end_of_the_base_gate_and_go_with_the_first_turn() {
    let mut task = task_at_its_base_gate();
    task.queue_message(MessageDelivery::Now, "Начни с тестов");
    let effects_during_the_base_gate = task.effects();
    finish_command(&mut task, "make test", Some(2), false, "login is broken");
    finish_the_base_gate(&mut task, false);
    task.queue_message(MessageDelivery::AfterTurn, "И не трогай вход");
    let effects_at_the_red_result = task.effects();
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::CONTINUE);
    task.open_session_for("implement", "claude");

    assert_eq!(effects_during_the_base_gate, [base_gate_of_three_steps()]);
    assert_eq!(effects_at_the_red_result, []);
    let messages: Vec<String> = task
        .due_prompt()
        .messages
        .iter()
        .map(|message| task.body_text(message))
        .collect();
    assert_eq!(messages, ["Начни с тестов", "И не трогай вход"]);
}

#[test]
fn task_abandoned_during_the_base_gate_closes_at_once() {
    let mut task = task_at_its_base_gate();
    finish_command(&mut task, "make build", Some(1), false, "broken");

    task.handle(TaskCommand::Abandon);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn base_gate_cut_off_by_a_restart_starts_over_without_its_earlier_red_commands() {
    let mut task = task_at_its_base_gate();
    finish_command(&mut task, "make build", Some(1), false, "broken");

    task.restart_the_daemon();
    let effects_after_the_restart = task.effects();
    finish_command(&mut task, "make test", Some(2), false, "login is broken");
    finish_the_base_gate(&mut task, false);

    assert_eq!(effects_after_the_restart, [base_gate_of_three_steps()]);
    assert_eq!(names_of_the_red_commands(&task), ["make test"]);
}

#[test]
fn red_base_gate_outlives_a_restart() {
    let mut task = task_with_a_red_base_gate();
    let item_before_the_restart = task.only_attention_item();

    let recorded = task.restart_the_daemon();

    assert_eq!(
        kinds(&recorded),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(task.only_attention_item(), item_before_the_restart);
    assert_eq!(task.effects(), []);
}

#[test]
fn late_result_of_a_base_gate_that_runs_again_moves_nothing() {
    let mut task = task_with_a_red_base_gate();
    let attention = task.only_attention_item().number;
    task.answer(attention, DecisionOption::RETRY);
    let state_of_the_running_base_gate = task.state().clone();
    let mut state = state_of_the_running_base_gate.clone();

    for (kind, sequence_number) in [
        EventKind::CheckCommandFinished {
            check: CheckKind::BaseGate,
            command: "make build".to_owned(),
            exit_code: None,
            timed_out: false,
            tests: None,
        },
        finished(true),
        EventKind::CheckCancelled {
            check: CheckKind::BaseGate,
        },
    ]
    .into_iter()
    .zip(100..)
    {
        let written_without_a_step = Occurrence {
            task: Some(TASK_NUMBER),
            ..Occurrence::new(task.now(), kind)
        };
        state.apply(&Event::new(
            sequence_number,
            "demo",
            written_without_a_step,
            None,
        ));
    }

    assert_eq!(state, state_of_the_running_base_gate);
}

#[test]
fn repeated_setup_is_followed_by_the_base_gate() {
    let mut task = TaskInJournal::created_from(THREE_STEPS);
    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Setup,
        exit_code: Some(1),
        timed_out: false,
    });
    let item = task.only_attention_item();
    let effects_after_the_failure = task.effects();

    task.answer(item.number, DecisionOption::RETRY);
    task.prepare_the_copy();

    assert_eq!(item.matter.reason(), AttentionReason::CopySetupFailed);
    assert_eq!(effects_after_the_failure, []);
    assert_eq!(task.effects(), [base_gate_of_three_steps()]);
}
