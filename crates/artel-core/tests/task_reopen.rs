mod task_in_journal;

use artel_core::task::{
    Continuation, Effect, NewTask, Remark, RemarkPlace, TaskCommand, TaskCommandRefusal, TaskState,
};
use artel_proto::{
    AcceptedWork, ContinuedTask, CopyScript, EventKind, Occurrence, TaskOutcome, WrittenRemark,
};
use task_in_journal::{
    DemoProject, SECONDS_BETWEEN_EVENTS, TASK_NUMBER, TaskInJournal, kinds, owned, session_for,
};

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

const PROTECTED_AND_COUNTED_TESTS: &str =
    "[gate]\ncount = \"make count\"\nprotect = [\"tests/**\"]\n";

const GATED_STEPS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]

[[step]]
id = "polish"
instruction = "Доработай."
gate = ["make test"]
"#;

const TESTS_BEFORE_THE_WORK: u64 = 12;
const COMMIT_BEFORE_THE_FIRST_TURN: &str = "commit-before-the-first-turn";
const ACCEPTED_COMMIT: &str = "commit-of-the-accepted-step";

fn continued_task(accepted_work: Option<AcceptedWork>) -> ContinuedTask {
    ContinuedTask {
        task: TASK_NUMBER,
        copy_of_task: None,
        saved_work: None,
        accepted_work,
    }
}

fn accepted_work(commit: Option<&str>, tests: Option<u64>) -> AcceptedWork {
    AcceptedWork {
        commit: commit.map(str::to_owned),
        tests,
        main_commits_not_counted: Vec::new(),
    }
}

fn project_with_gated_steps() -> DemoProject {
    DemoProject::with_config_and_feature_template(PROTECTED_AND_COUNTED_TESTS, GATED_STEPS)
}

fn gated_task_with_a_ready_copy() -> TaskInJournal {
    let mut task = TaskInJournal::created_in(project_with_gated_steps());
    task.prepare_the_copy();
    task
}

fn gated_task_before_its_first_turn() -> TaskInJournal {
    let mut task = gated_task_with_a_ready_copy();
    task.handle(TaskCommand::RecordBaseGateCommand {
        command: "make test".to_owned(),
        exit_code: Some(0),
        timed_out: false,
        duration_milliseconds: 1_500,
    });
    task.handle(TaskCommand::RecordBaseGateFinished { passed: true });
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    task.open_session_for("implement", "claude");
    task.save_a_checkpoint(COMMIT_BEFORE_THE_FIRST_TURN);
    task
}

fn task_going_on_from(accepted_work: Option<AcceptedWork>) -> TaskInJournal {
    let mut task = TaskInJournal::created_to_continue(
        project_with_gated_steps(),
        continued_task(accepted_work),
    );
    task.prepare_the_copy();
    task
}

fn end_the_step_with(task: &mut TaskInJournal, tests: u64) {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.count_the_tests(tests);
}

fn question_to_the_human(task: &TaskInJournal) -> String {
    let item = task.only_attention_item();
    item.matter.decision_point().unwrap().question.clone()
}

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
            continues: continued_task(None),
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
    assert_eq!(continues, &Some(continued_task(None)));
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
            continues: continued_task(None),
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

#[test]
fn accepted_work_is_the_state_before_the_first_turn_until_a_step_is_accepted() {
    let task_without_a_turn = gated_task_with_a_ready_copy();
    let mut task = gated_task_before_its_first_turn();
    let before_the_first_turn = task.state().accepted_work();

    end_the_step_with(&mut task, 14);
    task.finish_the_step_check(ACCEPTED_COMMIT, &[]);
    let after_the_first_step = task.state().accepted_work();
    end_the_step_with(&mut task, 9);
    task.handle(TaskCommand::Abandon);

    assert_eq!(
        task_without_a_turn.state().accepted_work(),
        accepted_work(None, None)
    );
    assert_eq!(
        before_the_first_turn,
        accepted_work(
            Some(COMMIT_BEFORE_THE_FIRST_TURN),
            Some(TESTS_BEFORE_THE_WORK)
        )
    );
    assert_eq!(
        after_the_first_step,
        accepted_work(Some(ACCEPTED_COMMIT), Some(14))
    );
    assert_eq!(task.state().accepted_work(), after_the_first_step);
}

#[test]
fn task_after_a_done_one_runs_the_base_gate_and_counts_its_tests_anew() {
    let task = task_going_on_from(None);

    assert_eq!(
        task.only_effect(),
        Effect::RunBaseGate {
            commands: owned(&["make test"])
        }
    );
    assert_eq!(task.state().accepted_work(), accepted_work(None, None));
}

#[test]
fn task_after_an_abandoned_one_goes_on_from_its_accepted_work_without_a_base_gate() {
    let from_the_abandoned_task = accepted_work(Some(ACCEPTED_COMMIT), Some(14));
    let mut task = task_going_on_from(Some(from_the_abandoned_task.clone()));

    assert_eq!(task.effects(), [session_for("implement")]);
    task.open_session_for("implement", "claude");
    task.save_a_checkpoint(COMMIT_BEFORE_THE_FIRST_TURN);
    assert_eq!(task.state().accepted_work(), from_the_abandoned_task);

    end_the_step_with(&mut task, 13);
    assert_eq!(
        task.only_effect(),
        Effect::CheckStep {
            step: "implement".to_owned(),
            comparison_point: Some(ACCEPTED_COMMIT.to_owned()),
            protected_paths: owned(&["tests/**"]),
            looks_for_uncommitted_files: false,
        }
    );
    task.finish_the_step_check("commit-of-the-check", &["tests/login.txt"]);
    assert_eq!(
        question_to_the_human(&task),
        "Protected files changed: tests/login.txt. \
         The number of tests went down: 14 before, 13 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn unknown_number_of_tests_of_an_abandoned_task_is_counted_before_the_first_turn() {
    let mut task = task_going_on_from(Some(accepted_work(Some(ACCEPTED_COMMIT), None)));

    assert_eq!(
        task.only_effect(),
        Effect::CountTests {
            command: "make count".to_owned()
        }
    );
    task.count_the_tests(TESTS_BEFORE_THE_WORK);

    assert_eq!(task.effects(), [session_for("implement")]);
    assert_eq!(
        task.state().accepted_work(),
        accepted_work(Some(ACCEPTED_COMMIT), Some(TESTS_BEFORE_THE_WORK))
    );
}

#[test]
fn task_after_one_abandoned_before_its_first_turn_starts_from_its_own_checkpoint() {
    let mut task = task_going_on_from(Some(accepted_work(None, Some(TESTS_BEFORE_THE_WORK))));

    task.open_session_for("implement", "claude");
    task.save_a_checkpoint(COMMIT_BEFORE_THE_FIRST_TURN);

    assert_eq!(
        task.state().accepted_work(),
        accepted_work(
            Some(COMMIT_BEFORE_THE_FIRST_TURN),
            Some(TESTS_BEFORE_THE_WORK)
        )
    );
}

#[test]
fn sync_the_abandoned_task_left_uncounted_is_still_named_as_a_possible_cause() {
    let mut task = task_going_on_from(Some(AcceptedWork {
        main_commits_not_counted: owned(&["main-commit"]),
        ..accepted_work(Some(ACCEPTED_COMMIT), Some(14))
    }));
    task.open_session_for("implement", "claude");

    end_the_step_with(&mut task, 13);
    task.finish_the_step_check("commit-of-the-check", &[]);

    assert_eq!(
        question_to_the_human(&task),
        "The number of tests went down: 14 before, 13 now. The tests were not counted right after \
         a sync with the main branch, so its changes may be the cause. \
         Accept this and pass step `implement`?"
    );
}

#[test]
fn work_taken_over_is_handed_on_by_a_task_abandoned_without_a_turn() {
    let from_the_first_task = AcceptedWork {
        main_commits_not_counted: owned(&["main-commit"]),
        ..accepted_work(Some(ACCEPTED_COMMIT), Some(14))
    };
    let mut task = task_going_on_from(Some(from_the_first_task.clone()));

    task.handle(TaskCommand::Abandon);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.state().accepted_work(), from_the_first_task);
}
