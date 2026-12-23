mod task_in_journal;

use artel_core::task::{Effect, FailedGateCommand, TaskCommand, TaskCommandRefusal, TurnPrompt};
use artel_proto::{AttentionReason, CeilingChoice, EventKind, TaskOutcome};
use task_in_journal::{TASK_NUMBER, TaskInJournal, kinds};

const IMPLEMENT_WITH_TWO_ATTEMPTS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo build", "cargo test"]
max_attempts = 2
"#;

const PLAN_WITH_APPROVAL: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
"#;

const TEST_OUTPUT: &str = "running 2 tests\ntest resume ... FAILED";

fn task_with_a_running_gate(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_at_the_attempt_ceiling() -> (TaskInJournal, u64) {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let events = task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);
    let raised_by = events[1].sequence_number;
    (task, raised_by)
}

fn numbered_lines(count: u32) -> String {
    (1..=count)
        .map(|number| format!("line {number}\n"))
        .collect()
}

#[test]
fn red_gate_gives_the_agent_a_turn_about_the_failed_command() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);

    let events = task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);

    assert_eq!(kinds(&events), [EventKind::GateFinished { passed: false }]);
    let output_of_the_command = task
        .events()
        .into_iter()
        .find(|event| matches!(event.occurrence.kind, EventKind::GateCommandFinished { .. }))
        .unwrap()
        .body;
    assert!(output_of_the_command.is_some());
    assert_eq!(
        task.only_effect(),
        Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 2,
            prompt: TurnPrompt::GateFailure {
                attempt: 1,
                failed_command: Some(FailedGateCommand {
                    command: "cargo test".to_owned(),
                    exit_code: Some(101),
                    output: output_of_the_command,
                }),
            },
        }
    );
}

#[test]
fn turn_after_a_red_gate_carries_the_tail_of_the_output() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.fail_the_gate_on("cargo test", 101, &numbered_lines(250));
    let Effect::StartTurn { prompt, .. } = task.only_effect() else {
        panic!("no turn is due: {:?}", task.effects());
    };

    let text = task.render(&prompt);

    assert!(
        text.starts_with(
            "Gate attempt 1 failed: `cargo test` exited with code 101.\n\nThe end of its output:\nline 51\nline 52\n"
        ),
        "{text}"
    );
    assert!(
        text.ends_with("line 250\n\nFix the cause and signal again that the step is ready."),
        "{text}"
    );
    assert_eq!(text.lines().count(), 3 + 200 + 2);
}

#[test]
fn command_that_passed_is_not_named_as_the_failed_one() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.handle_with_output(
        TaskCommand::RecordGateCommand {
            attempt: 1,
            command: "cargo build".to_owned(),
            exit_code: Some(0),
            duration_milliseconds: 900,
        },
        "Finished",
    );

    task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);

    let Effect::StartTurn {
        prompt: TurnPrompt::GateFailure { failed_command, .. },
        ..
    } = task.only_effect()
    else {
        panic!("no turn about the gate is due: {:?}", task.effects());
    };
    assert_eq!(failed_command.unwrap().command, "cargo test");
}

#[test]
fn gate_after_a_red_one_is_the_next_attempt() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(task.state().attempt(), Some(2));
    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 2, .. }
    ));
}

#[test]
fn green_gate_after_a_red_one_passes_the_step() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.finish_the_gate(true);

    assert_eq!(events[0].occurrence.attempt, Some(2));
    assert_eq!(kinds(&events)[1], EventKind::StepPassed);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn red_gate_at_the_ceiling_raises_a_decision_instead_of_a_turn() {
    let mut task = task_with_a_running_gate(IMPLEMENT_WITH_TWO_ATTEMPTS);
    task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);

    assert_eq!(
        kinds(&events),
        [
            EventKind::GateFinished { passed: false },
            EventKind::AttentionRaised {
                reason: AttentionReason::AttemptCeiling
            },
        ]
    );
    assert_eq!(events[1].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(task.effects(), []);
    assert_eq!(
        task.state().open_attention().unwrap().raised_by(),
        events[1].sequence_number
    );
}

#[test]
fn more_attempts_at_the_ceiling_give_the_withheld_turn() {
    let (mut task, raised_by) = task_at_the_attempt_ceiling();

    let events = task.handle(TaskCommand::AnswerCeiling {
        attention: raised_by,
        choice: CeilingChoice::Continue,
    });

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: raised_by,
            choice: Some(CeilingChoice::Continue)
        }]
    );
    assert_eq!(task.state().open_attention(), None);
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn {
            turn: 3,
            prompt: TurnPrompt::GateFailure { attempt: 2, .. },
            ..
        }
    ));
}

#[test]
fn ceiling_comes_back_after_as_many_attempts_again() {
    let (mut task, raised_by) = task_at_the_attempt_ceiling();
    task.handle(TaskCommand::AnswerCeiling {
        attention: raised_by,
        choice: CeilingChoice::Continue,
    });
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let third_red_gate = task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let fourth_red_gate = task.fail_the_gate_on("cargo test", 101, TEST_OUTPUT);

    assert_eq!(
        kinds(&third_red_gate),
        [EventKind::GateFinished { passed: false }]
    );
    assert_eq!(fourth_red_gate[0].occurrence.attempt, Some(4));
    assert_eq!(
        kinds(&fourth_red_gate)[1],
        EventKind::AttentionRaised {
            reason: AttentionReason::AttemptCeiling
        }
    );
}

#[test]
fn abandoning_at_the_ceiling_closes_the_task_and_folds_its_copy() {
    let (mut task, raised_by) = task_at_the_attempt_ceiling();

    let events = task.handle(TaskCommand::AnswerCeiling {
        attention: raised_by,
        choice: CeilingChoice::Abandon,
    });

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::AttentionResolved {
                choice: Some(CeilingChoice::Abandon),
                ..
            },
            EventKind::TaskClosed {
                outcome: TaskOutcome::Abandoned,
                steps: 0,
                returns: 0,
                ..
            },
        ]
    ));
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn ceiling_answer_must_name_the_open_decision() {
    let (mut task, raised_by) = task_at_the_attempt_ceiling();

    let refusal = task
        .try_handle(TaskCommand::AnswerCeiling {
            attention: raised_by + 100,
            choice: CeilingChoice::Continue,
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NoSuchCeilingDecision {
            task: TASK_NUMBER,
            attention: raised_by + 100
        }
    );
}

#[test]
fn approval_is_not_answered_as_a_ceiling() {
    let mut task = TaskInJournal::created_from(PLAN_WITH_APPROVAL);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();
    let approval_raised_by = events[1].sequence_number;

    let refusal = task
        .try_handle(TaskCommand::AnswerCeiling {
            attention: approval_raised_by,
            choice: CeilingChoice::Abandon,
        })
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NoSuchCeilingDecision {
            task: TASK_NUMBER,
            attention: approval_raised_by
        }
    );
}
