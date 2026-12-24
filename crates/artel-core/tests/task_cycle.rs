mod task_in_journal;

use artel_core::attention::AttentionMatter;
use artel_core::task::{
    Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal, TaskState, TurnPrompt,
};
use artel_proto::{
    Approval, AttentionReason, CopyScript, EventKind, SignalSource, StepMode, TaskOutcome,
};
use task_in_journal::{TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds, prompt_of};

const PLAN_THEN_IMPLEMENT: &str = r#"
name = "feature"
description = "Новая функция: план и реализация"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
gate = ["cargo build", "cargo test"]
"#;

const STEP_WITHOUT_CONDITIONS: &str = r#"
name = "feature"

[[step]]
id = "note"
instruction = "Запиши находки."
"#;

const DIALOG_PLAN: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
mode = "dialog"
approve = true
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

fn plan_instruction() -> TurnPrompt {
    prompt_of(HarnessNote::Instruction {
        task_title: TASK_TITLE.to_owned(),
        instruction: "Составь план.".to_owned(),
    })
}

fn task_ready_for_its_first_turn(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

#[test]
fn created_task_records_its_steps_whole_and_enters_the_first_one() {
    let task = TaskInJournal::created_from(PLAN_THEN_IMPLEMENT);

    let events = task.events();

    let EventKind::TaskCreated {
        title,
        workflow,
        steps,
    } = &events[0].occurrence.kind
    else {
        panic!("first event: {:?}", events[0]);
    };
    assert_eq!(title, TASK_TITLE);
    assert_eq!(workflow, "feature");
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].id, "plan");
    assert_eq!(steps[0].instruction, "Составь план.");
    assert_eq!(steps[0].mode, StepMode::Auto);
    assert_eq!(steps[0].approval, Some(Approval::ByDecisionMode));
    assert_eq!(steps[0].return_step, "plan");
    assert_eq!(steps[1].gate, ["cargo build", "cargo test"]);
    assert_eq!(steps[1].max_attempts, 3);
    assert_eq!(events[1].occurrence.kind, EventKind::StepEntered);
    assert_eq!(events[1].occurrence.task, Some(TASK_NUMBER));
    assert_eq!(events[1].occurrence.step.as_deref(), Some("plan"));
    assert_eq!(events[1].occurrence.role.as_deref(), Some("implement"));
}

#[test]
fn new_task_asks_for_its_copy_before_anything_else() {
    let task = TaskInJournal::created_from(PLAN_THEN_IMPLEMENT);

    assert_eq!(task.effects(), [Effect::PrepareCopy]);
}

#[test]
fn failed_copy_setup_starts_no_turn() {
    let mut task = TaskInJournal::created_from(PLAN_THEN_IMPLEMENT);

    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Setup,
        exit_code: Some(2),
        timed_out: false,
    });

    assert_eq!(task.effects(), []);
}

#[test]
fn copy_prepared_after_the_task_was_abandoned_is_still_folded() {
    let mut task = TaskInJournal::created_from(PLAN_THEN_IMPLEMENT);
    task.handle(TaskCommand::Abandon);
    assert_eq!(task.effects(), []);

    task.prepare_the_copy();

    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn prepared_copy_asks_for_a_session_of_the_role_of_the_step() {
    let mut task = TaskInJournal::created_from(PLAN_THEN_IMPLEMENT);

    task.prepare_the_copy();

    assert_eq!(
        task.effects(),
        [Effect::OpenSession {
            role: "implement".to_owned()
        }]
    );
}

#[test]
fn first_turn_carries_the_task_and_the_instruction_of_the_step() {
    let task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);

    let effect = task.only_effect();

    assert_eq!(
        effect,
        Effect::StartTurn {
            step: "plan".to_owned(),
            turn: 1,
            prompt: plan_instruction(),
        }
    );
    assert_eq!(
        task.render(&plan_instruction()),
        "Task: Подписка с курсором\n\nСоставь план."
    );
}

#[test]
fn started_turn_is_recorded_with_its_number_step_and_agent() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);

    let events = task.handle(TaskCommand::RecordTurnStarted { turn: 1 });

    assert_eq!(kinds(&events), [EventKind::TurnStarted]);
    assert_eq!(events[0].occurrence.turn, Some(1));
    assert_eq!(events[0].occurrence.step.as_deref(), Some("plan"));
    assert_eq!(events[0].occurrence.agent.as_deref(), Some("claude"));
    assert_eq!(task.effects(), []);
}

#[test]
fn ready_signal_of_the_agent_starts_the_gate_when_its_turn_ends() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::ApproveStep);
    let turn = task.start_the_due_turn();

    let signalled = task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    let effects_while_the_turn_runs = task.effects();
    task.end_turn(turn);

    assert_eq!(
        kinds(&signalled),
        [EventKind::ReadySignalled {
            source: SignalSource::Agent
        }]
    );
    assert_eq!(effects_while_the_turn_runs, []);
    assert_eq!(
        task.effects(),
        [Effect::RunGate {
            step: "implement".to_owned(),
            attempt: 1,
            commands: vec!["cargo build".to_owned(), "cargo test".to_owned()],
        }]
    );
}

#[test]
fn turn_without_a_signal_leaves_the_step_waiting_for_one() {
    let mut task = task_ready_for_its_first_turn(STEP_WITHOUT_CONDITIONS);
    let turn = task.start_the_due_turn();

    task.end_turn(turn);

    assert_eq!(task.effects(), []);
    assert_eq!(task.state().current_step().unwrap().id, "note");
    assert_eq!(
        task.only_attention_item().matter,
        AttentionMatter::NoReadySignal
    );
}

#[test]
fn ready_signal_of_the_human_closes_a_step_after_a_turn_without_signal() {
    let mut task = task_ready_for_its_first_turn(STEP_WITHOUT_CONDITIONS);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);

    let events = task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::ReadySignalled {
                source: SignalSource::Human
            },
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepPassed,
            EventKind::TaskClosed { .. },
        ]
    ));
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn step_without_conditions_passes_on_the_signal_and_closes_the_task() {
    let mut task = task_ready_for_its_first_turn(STEP_WITHOUT_CONDITIONS);

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::TurnEnded { .. },
            EventKind::StepPassed,
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                steps: 1,
                returns: 0,
                ..
            },
        ]
    ));
}

#[test]
fn step_with_approval_waits_for_the_human_after_the_signal() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        kinds(&events)[1..],
        [EventKind::AttentionRaised {
            reason: AttentionReason::Approval
        }]
    );
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), AttentionReason::Approval);
    assert_eq!(attention_item.number, events[1].sequence_number);
    assert_eq!(task.effects(), []);
}

#[test]
fn approval_passes_the_step_and_enters_the_next_one() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);
    let raised = task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.handle(TaskCommand::ApproveStep);

    assert_eq!(
        kinds(&events),
        [
            EventKind::StepApproved,
            EventKind::AttentionResolved {
                raised: raised[1].sequence_number,
                choice: None,
                text: None,
            },
            EventKind::StepPassed,
            EventKind::StepEntered,
        ]
    );
    assert_eq!(events[3].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(
        task.only_effect(),
        Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 2,
            prompt: prompt_of(HarnessNote::Instruction {
                task_title: TASK_TITLE.to_owned(),
                instruction: "Реализуй утверждённый план.".to_owned(),
            }),
        }
    );
}

#[test]
fn task_of_two_steps_passes_both_and_folds_its_copy() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::ApproveStep);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.finish_the_gate(true);

    assert_eq!(events[0].occurrence.attempt, Some(1));
    assert_eq!(
        kinds(&events),
        [
            EventKind::GateFinished { passed: true },
            EventKind::StepPassed,
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                steps: 2,
                returns: 0,
                agent_milliseconds: 40_000,
                human_wait_milliseconds: 10_000,
            },
        ]
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn folded_copy_of_a_closed_task_leaves_nothing_to_do() {
    let mut task = task_ready_for_its_first_turn(STEP_WITHOUT_CONDITIONS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Teardown,
        exit_code: Some(0),
        timed_out: false,
    });

    assert_eq!(task.effects(), []);
}

#[test]
fn fold_of_the_journal_gives_the_state_built_event_by_event() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::ApproveStep);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    let folded = TaskState::fold(TASK_NUMBER, &task.events()).unwrap();

    assert_eq!(&folded, task.state());
    assert_eq!(TaskState::fold(TASK_NUMBER + 1, &task.events()), None);
}

#[test]
fn dialog_step_starts_no_turn_by_itself() {
    let mut task = task_ready_for_its_first_turn(DIALOG_PLAN);

    let effects_on_entry = task.effects();
    let events = task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(effects_on_entry, []);
    assert_eq!(
        kinds(&events),
        [
            EventKind::ReadySignalled {
                source: SignalSource::Human
            },
            EventKind::AttentionRaised {
                reason: AttentionReason::Approval
            },
        ]
    );
}

#[test]
fn step_of_another_role_asks_for_a_session_of_that_role() {
    let mut task = task_ready_for_its_first_turn(IMPLEMENT_THEN_REVIEW_BY_ANOTHER_ROLE);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let effects_before_the_session = task.effects();
    task.open_session_for("review", "codex");

    assert_eq!(
        effects_before_the_session,
        [Effect::OpenSession {
            role: "review".to_owned()
        }]
    );
    assert!(matches!(
        task.only_effect(),
        Effect::StartTurn { turn: 2, .. }
    ));
}

#[test]
fn human_cannot_signal_ready_while_the_step_waits_for_approval() {
    let mut task = task_ready_for_its_first_turn(PLAN_THEN_IMPLEMENT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let events_before = task.events().len();

    let refusal = task
        .try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman))
        .unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::NotAwaitingReadySignal { task: TASK_NUMBER }
    );
    assert_eq!(task.events().len(), events_before);
}

#[test]
fn closed_task_refuses_the_commands_of_the_human() {
    let mut task = task_ready_for_its_first_turn(STEP_WITHOUT_CONDITIONS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let refusal = task.try_handle(TaskCommand::ApproveStep).unwrap_err();

    assert_eq!(
        refusal,
        TaskCommandRefusal::TaskClosed { task: TASK_NUMBER }
    );
}
