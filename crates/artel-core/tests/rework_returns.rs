mod task_in_journal;

use artel_core::attention::DecisionOption;
use artel_core::task::{
    Effect, HarnessNote, Remark, RemarkPlace, Rework, TaskCommand, TaskCommandRefusal, TurnPrompt,
};
use artel_proto::{AttentionReason, EventKind, TaskOutcome, WrittenRemark};
use task_in_journal::{TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds};

const IMPLEMENT_THEN_REVIEW_WITH_ONE_RETURN: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["cargo test"]
base_gate = false

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "implement"
max_returns = 1
"#;

const PLAN_WITHOUT_ON_FAIL: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
"#;

fn remark_in_code() -> Remark {
    Remark {
        text: "Курсор теряется при пустом журнале.".to_owned(),
        place: Some(RemarkPlace {
            file: "src/journal.rs".to_owned(),
            line: Some(42),
        }),
    }
}

fn remark_on_a_file() -> Remark {
    Remark {
        text: "Нет теста на обрыв.".to_owned(),
        place: Some(RemarkPlace {
            file: "tests/journal.rs".to_owned(),
            line: None,
        }),
    }
}

fn remark_in_general() -> Remark {
    Remark {
        text: "Сообщение об ошибке не называет файл.".to_owned(),
        place: None,
    }
}

fn pass_implement_and_show_the_review(task: &mut TaskInJournal) {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
}

fn task_under_review() -> TaskInJournal {
    let mut task = TaskInJournal::created_from(IMPLEMENT_THEN_REVIEW_WITH_ONE_RETURN);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    pass_implement_and_show_the_review(&mut task);
    task
}

fn task_under_review_after_its_only_return() -> TaskInJournal {
    let mut task = task_under_review();
    task.handle(TaskCommand::AddRemark(remark_in_code()));
    task.handle(TaskCommand::RejectStep);
    pass_implement_and_show_the_review(&mut task);
    task
}

#[test]
fn remarks_pile_up_while_the_step_is_under_review() {
    let mut task = task_under_review();

    let events = task.handle(TaskCommand::AddRemark(remark_in_code()));
    task.handle(TaskCommand::AddRemark(remark_on_a_file()));
    task.handle(TaskCommand::AddRemark(remark_in_general()));

    assert_eq!(
        kinds(&events),
        [EventKind::RemarkAdded(WrittenRemark {
            text: "Курсор теряется при пустом журнале.".to_owned(),
            file: Some("src/journal.rs".to_owned()),
            line: Some(42),
        })]
    );
    assert_eq!(
        task.state().remarks(),
        [remark_in_code(), remark_on_a_file(), remark_in_general()]
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn rejection_returns_to_the_step_of_on_fail_with_all_remarks_in_one_turn() {
    let mut task = task_under_review();
    task.handle(TaskCommand::AddRemark(remark_in_code()));
    task.handle(TaskCommand::AddRemark(remark_on_a_file()));
    task.handle(TaskCommand::AddRemark(remark_in_general()));

    let events = task.handle(TaskCommand::RejectStep);

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepRejected,
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepReturned { to },
            EventKind::StepEntered,
        ] if to == "implement"
    ));
    assert_eq!(events[2].occurrence.step.as_deref(), Some("review"));
    assert_eq!(events[3].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(task.state().remarks(), []);
    let rework_prompt = TurnPrompt {
        notes: vec![
            HarnessNote::Rework {
                step: "implement".to_owned(),
                rework: Rework {
                    rejected_step: "review".to_owned(),
                    remarks: vec![remark_in_code(), remark_on_a_file(), remark_in_general()],
                },
            },
            HarnessNote::Instruction {
                task_title: TASK_TITLE.to_owned(),
                instruction: "Реализуй.".to_owned(),
            },
        ],
        answers: Vec::new(),
        messages: Vec::new(),
    };
    assert_eq!(
        task.effects(),
        [Effect::StartTurn {
            step: "implement".to_owned(),
            turn: 3,
            prompt: rework_prompt.clone(),
        }]
    );
    assert_eq!(
        task.render(&rework_prompt),
        "The human rejected step `review`, the task is back on step `implement`.\n\
         \n\
         Remarks:\n\
         1. src/journal.rs:42: Курсор теряется при пустом журнале.\n\
         2. tests/journal.rs: Нет теста на обрыв.\n\
         3. Сообщение об ошибке не называет файл.\n\
         \n\
         Task: Подписка с курсором\n\
         \n\
         Реализуй."
    );
}

#[test]
fn rejection_without_on_fail_returns_to_the_same_step() {
    let mut task = TaskInJournal::created_from(PLAN_WITHOUT_ON_FAIL);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::AddRemark(remark_in_general()));

    let events = task.handle(TaskCommand::RejectStep);

    assert_eq!(
        kinds(&events)[2],
        EventKind::StepReturned {
            to: "plan".to_owned()
        }
    );
    let Effect::StartTurn { step, prompt, .. } = task.only_effect() else {
        panic!("no turn is due: {:?}", task.effects());
    };
    assert_eq!(step, "plan");
    assert!(
        task.render(&prompt)
            .starts_with("The human rejected step `plan`.\n\nRemarks:\n1. Сообщение"),
    );
}

#[test]
fn gate_attempts_start_over_on_the_returned_step() {
    let mut task = TaskInJournal::created_from(IMPLEMENT_THEN_REVIEW_WITH_ONE_RETURN);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.fail_the_gate_on("cargo test", 101, "test resume ... FAILED");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.handle(TaskCommand::RejectStep);

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 1, .. }
    ));
}

#[test]
fn approval_after_the_rework_passes_the_step_and_drops_its_remarks() {
    let mut task = task_under_review_after_its_only_return();
    task.handle(TaskCommand::AddRemark(remark_in_general()));

    let events = task.handle(TaskCommand::ApproveStep);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::StepApproved,
            EventKind::AttentionResolved { .. },
            EventKind::StepPassed,
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                steps: 3,
                returns: 1,
                ..
            },
        ]
    ));
    assert_eq!(task.state().remarks(), []);
}

#[test]
fn rejection_beyond_max_returns_stops_the_task_at_a_decision() {
    let mut task = task_under_review_after_its_only_return();
    task.handle(TaskCommand::AddRemark(remark_on_a_file()));

    let events = task.handle(TaskCommand::RejectStep);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::StepRejected,
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::AttentionRaised {
                reason: AttentionReason::ReturnCeiling
            },
        ]
    ));
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().current_step().unwrap().id, "review");
    assert_eq!(task.state().remarks(), [remark_on_a_file()]);
}

#[test]
fn one_more_return_at_the_ceiling_delivers_the_remarks_of_the_last_review() {
    let mut task = task_under_review_after_its_only_return();
    task.handle(TaskCommand::AddRemark(remark_on_a_file()));
    let rejected = task.handle(TaskCommand::RejectStep);
    let raised_by = rejected[2].sequence_number;

    let events = task.answer(raised_by, DecisionOption::CONTINUE);

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::AttentionResolved {
                choice: Some(choice),
                ..
            },
            EventKind::StepReturned { .. },
            EventKind::StepEntered,
        ] if choice == DecisionOption::CONTINUE
    ));
    let prompt = task.due_prompt();
    let [HarnessNote::Rework { rework, .. }, _] = &prompt.notes[..] else {
        panic!("no rework turn is due: {:?}", task.effects());
    };
    assert_eq!(rework.remarks, [remark_on_a_file()]);
}

#[test]
fn abandoning_at_the_return_ceiling_closes_the_task() {
    let mut task = task_under_review_after_its_only_return();
    let rejected = task.handle(TaskCommand::RejectStep);

    let events = task.answer(rejected[2].sequence_number, DecisionOption::ABANDON);

    assert!(matches!(
        kinds(&events)[..],
        [
            EventKind::AttentionResolved { .. },
            EventKind::TaskClosed {
                outcome: TaskOutcome::Abandoned,
                steps: 2,
                returns: 1,
                ..
            },
        ]
    ));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn remark_and_rejection_are_refused_outside_a_review() {
    let mut task = TaskInJournal::created_from(IMPLEMENT_THEN_REVIEW_WITH_ONE_RETURN);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.start_the_due_turn();

    let remark_refusal = task
        .try_handle(TaskCommand::AddRemark(remark_in_general()))
        .unwrap_err();
    let rejection_refusal = task.try_handle(TaskCommand::RejectStep).unwrap_err();

    assert_eq!(
        remark_refusal,
        TaskCommandRefusal::NoStepUnderReview { task: TASK_NUMBER }
    );
    assert_eq!(
        rejection_refusal,
        TaskCommandRefusal::NoStepUnderReview { task: TASK_NUMBER }
    );
}
