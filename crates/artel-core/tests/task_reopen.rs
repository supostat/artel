mod task_in_journal;

use artel_core::task::{
    Continuation, NewTask, Remark, RemarkPlace, TaskCommand, TaskCommandRefusal, TaskState,
};
use artel_proto::{ContinuedTask, CopyScript, EventKind, Occurrence, TaskOutcome, WrittenRemark};
use task_in_journal::{DemoProject, SECONDS_BETWEEN_EVENTS, TASK_NUMBER, TaskInJournal, kinds};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const NUMBER_OF_THE_NEW_TASK: u64 = 2;

const ONE_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
"#;

const APPROVED_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
approve = true
"#;

fn remark_in_code() -> Remark {
    Remark {
        text: "Курсор теряется.".to_owned(),
        place: Some(RemarkPlace {
            file: "src/journal.rs".to_owned(),
            line: Some(42),
        }),
    }
}

fn remark_in_general() -> Remark {
    Remark {
        text: "Слишком длинно.".to_owned(),
        place: None,
    }
}

fn with_a_session(mut task: TaskInJournal) -> TaskInJournal {
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn done(mut task: TaskInJournal) -> TaskInJournal {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    task
}

fn done_task() -> TaskInJournal {
    done(with_a_session(TaskInJournal::created_from(ONE_STEP)))
}

fn task_under_review() -> TaskInJournal {
    let mut task = with_a_session(TaskInJournal::created_from(APPROVED_STEP));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn creation_of_a_task(project: &DemoProject, continuation: Option<Continuation>) -> Occurrence {
    let mut creation = TaskState::creation(
        NewTask {
            number: NUMBER_OF_THE_NEW_TASK,
            title: "Подписка с курсором".to_owned(),
            existing_branch: Some(BRANCH.to_owned()),
            continuation,
        },
        &project.feature_template,
        &project.settings,
        project.opened_at,
    );
    creation.remove(0)
}

#[test]
fn remarks_to_a_closed_task_pile_up_outside_of_its_steps_and_change_nothing_else() {
    let mut task = done_task();
    let effects_before = task.effects();
    let events_before = task.events().len();

    let events = task.handle(TaskCommand::AddRemark(remark_in_code()));
    task.handle(TaskCommand::AddRemark(remark_in_general()));

    assert_eq!(
        kinds(&events),
        [EventKind::RemarkAdded(WrittenRemark {
            text: "Курсор теряется.".to_owned(),
            file: Some("src/journal.rs".to_owned()),
            line: Some(42),
        })]
    );
    assert_eq!(
        (&events[0].occurrence.step, &events[0].occurrence.role),
        (&None, &None)
    );
    assert_eq!(
        task.state().remarks(),
        [remark_in_code(), remark_in_general()]
    );
    assert_eq!(task.events().len(), events_before + 2);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
    assert_eq!(task.effects(), effects_before);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.folded_from_the_journal(), *task.state());
}

#[test]
fn remark_does_not_wake_a_task_whose_copy_is_folded() {
    let mut task = done_task();
    task.handle(TaskCommand::RecordCopyScript {
        script: CopyScript::Teardown,
        exit_code: Some(0),
        timed_out: false,
    });

    task.handle(TaskCommand::AddRemark(remark_in_general()));
    task.restart_the_daemon();
    let later_events = task.let_time_pass(SECONDS_BETWEEN_EVENTS);

    assert_eq!(task.effects(), []);
    assert_eq!(later_events, []);
    assert_eq!(task.state().remarks(), [remark_in_general()]);
}

#[test]
fn only_a_closed_task_takes_a_remark_without_a_step_under_review() {
    let mut task = with_a_session(TaskInJournal::created_from(ONE_STEP));

    let refusal_before_the_turn = task.try_handle(TaskCommand::AddRemark(remark_in_general()));
    task.start_the_due_turn();
    let refusal_during_the_turn = task.try_handle(TaskCommand::AddRemark(remark_in_general()));

    for refusal in [refusal_before_the_turn, refusal_during_the_turn] {
        assert_eq!(
            refusal.unwrap_err(),
            TaskCommandRefusal::NoStepUnderReview { task: TASK_NUMBER }
        );
    }
    assert_eq!(task.state().remarks(), []);
}

#[test]
fn remarks_never_handed_over_outlive_an_abandoned_review_and_an_approval_drops_them() {
    let mut abandoned = task_under_review();
    let mut approved = task_under_review();
    for task in [&mut abandoned, &mut approved] {
        task.handle(TaskCommand::AddRemark(remark_in_code()));
    }

    abandoned.handle(TaskCommand::Abandon);
    abandoned.handle(TaskCommand::AddRemark(remark_in_general()));
    approved.handle(TaskCommand::ApproveStep);

    assert_eq!(
        abandoned.state().remarks(),
        [remark_in_code(), remark_in_general()]
    );
    assert_eq!(approved.state().outcome(), Some(TaskOutcome::Done));
    assert_eq!(approved.state().remarks(), []);
}

#[test]
fn task_records_at_its_creation_the_task_it_continues_and_the_remarks_it_works_on() {
    let project = DemoProject::with_feature_template(ONE_STEP);

    let continuing = creation_of_a_task(
        &project,
        Some(Continuation {
            task: TASK_NUMBER,
            remarks: vec![remark_in_code(), remark_in_general()],
        }),
    );
    let on_its_own = creation_of_a_task(&project, None);

    let EventKind::TaskCreated {
        branch,
        continues,
        remarks,
        ..
    } = &continuing.kind
    else {
        panic!("{continuing:?}");
    };
    assert_eq!(branch.as_deref(), Some(BRANCH));
    assert_eq!(continues, &Some(ContinuedTask { task: TASK_NUMBER }));
    assert_eq!(
        remarks.iter().map(Remark::from).collect::<Vec<_>>(),
        [remark_in_code(), remark_in_general()]
    );
    let EventKind::TaskCreated {
        continues, remarks, ..
    } = &on_its_own.kind
    else {
        panic!("{on_its_own:?}");
    };
    assert_eq!((continues, &remarks[..]), (&None, &[][..]));
}

#[test]
fn remarks_the_task_was_created_with_are_not_piled_up_for_the_next_one() {
    let mut project = DemoProject::with_feature_template(ONE_STEP);
    let continuing = creation_of_a_task(
        &project,
        Some(Continuation {
            task: TASK_NUMBER,
            remarks: vec![remark_in_code()],
        }),
    );

    let event = project.journal.append(continuing).unwrap();
    let state = TaskState::fold(NUMBER_OF_THE_NEW_TASK, [&event]).unwrap();

    assert_eq!(state.remarks(), []);
}

#[test]
fn task_closed_by_an_earlier_version_takes_remarks() {
    let mut task = done(with_a_session(
        TaskInJournal::created_before_the_finish_was_recorded(ONE_STEP),
    ));

    task.handle(TaskCommand::AddRemark(remark_in_general()));

    assert_eq!(task.state().remarks(), [remark_in_general()]);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}
