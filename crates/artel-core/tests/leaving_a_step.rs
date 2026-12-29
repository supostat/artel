mod task_in_journal;

use artel_core::attention::{AgentQuestion, AttentionAnswer, DecisionPoint, PermissionRequest};
use artel_core::task::{
    Effect, HarnessNote, ReadySignal, Remark, SkippedStep, TaskCommand, TaskCommandRefusal,
    TurnPrompt,
};
use artel_proto::{
    AttentionReason, BranchLag, CheckKind, CheckedBranch, Event, EventKind, FinishedSync,
    MessageDelivery, StepLeave, TaskOutcome,
};
use task_in_journal::{
    DemoProject, PLAIN_INTERRUPTION, TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds, owned,
    session_for,
};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const FIRST_COMMIT: &str = "a000000000000000000000000000000000000000";
const COMMIT_OF_THE_CHECK: &str = "b000000000000000000000000000000000000000";

const THREE_STEPS: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 2

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "implement"
max_returns = 0
"#;

const BASE_GATE_BEFORE_THE_WORK: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const APPROVED_STEP_BEFORE_THE_LAST: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
approve = true

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 1
approve = true
"#;

const TWO_GATES: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false

[[step]]
id = "polish"
instruction = "Доделай."
gate = ["make test"]
base_gate = false
"#;

const PROTECTED_TESTS: &str = r#"
[gate]
protect = ["tests/**"]
"#;

const QUICK_CHECK: &str = r#"
[gate]
quick = ["make quick"]
"#;

const COUNTED_TESTS: &str = r#"
[gate]
count = "make count"
"#;

const PROTECTED_AND_COUNTED_TESTS: &str = r#"
[gate]
protect = ["tests/**"]
count = "make count"
"#;

const REBASE: &str = r#"sync = "rebase""#;

fn skip() -> TaskCommand {
    TaskCommand::LeaveStep(StepLeave::Skip)
}

fn return_to(step: &str) -> TaskCommand {
    TaskCommand::LeaveStep(StepLeave::Return {
        to: step.to_owned(),
        remark: None,
    })
}

fn return_to_with_a_remark(step: &str, remark: &str) -> TaskCommand {
    TaskCommand::LeaveStep(StepLeave::Return {
        to: step.to_owned(),
        remark: Some(remark.to_owned()),
    })
}

fn remark(text: &str) -> Remark {
    Remark {
        text: text.to_owned(),
        place: None,
    }
}

fn instruction(text: &str) -> HarnessNote {
    HarnessNote::Instruction {
        task_title: TASK_TITLE.to_owned(),
        instruction: text.to_owned(),
    }
}

fn skipped(steps: &[&str]) -> HarnessNote {
    HarnessNote::StepsSkipped {
        steps: steps
            .iter()
            .map(|step| SkippedStep {
                step: (*step).to_owned(),
                unmet_condition: None,
            })
            .collect(),
    }
}

fn returned(from: &str, to: &str, remarks: Vec<Remark>) -> HarnessNote {
    HarnessNote::ReturnedByTheHuman {
        from: from.to_owned(),
        to: to.to_owned(),
        remarks,
    }
}

fn task_with_a_ready_copy(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.save_a_checkpoint(FIRST_COMMIT);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_on_its_plan() -> TaskInJournal {
    task_with_a_ready_copy("", THREE_STEPS)
}

fn task_on_its_implement() -> TaskInJournal {
    let mut task = task_on_its_plan();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_in_its_gate() -> TaskInJournal {
    let mut task = task_on_its_implement();
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_under_review() -> TaskInJournal {
    let mut task = task_in_its_gate();
    task.finish_the_gate(true);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_at_its_attempt_ceiling() -> TaskInJournal {
    let mut task = task_in_its_gate();
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(false);
    task
}

fn last_step_on_its_branch(project_config: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        LAST_STEP,
    ));
    task.save_a_checkpoint(FIRST_COMMIT);
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task
}

fn step_in_its_sync(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        REBASE, template,
    ));
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind());
    task
}

fn branch_with(uncommitted: &[&str]) -> CheckedBranch {
    CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        unfinished_operation: None,
        uncommitted: owned(uncommitted),
        commits: vec![artel_proto::BranchCommit {
            commit: "c0ffee".to_owned(),
            author: "Agent".to_owned(),
            subject: "Add the cursor".to_owned(),
            earlier: false,
        }],
        lag: None,
    }
}

fn branch_behind() -> CheckedBranch {
    CheckedBranch {
        lag: Some(BranchLag {
            main_commit: "abc123".to_owned(),
            commits_behind: 2,
        }),
        ..branch_with(&[])
    }
}

fn is_in_its_sync(task: &TaskInJournal) -> bool {
    matches!(task.only_effect(), Effect::SynchronizeBranch { .. })
}

fn checks_its_branch(task: &TaskInJournal) -> bool {
    matches!(task.only_effect(), Effect::CheckBranch { .. })
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

fn notes_of_the_due_turn(task: &TaskInJournal) -> Vec<HarnessNote> {
    task.due_prompt().notes
}

fn gate_attempt_of(task: &TaskInJournal) -> u64 {
    let Effect::RunGate { attempt, .. } = task.only_effect() else {
        panic!("no gate is due: {:?}", task.effects());
    };
    attempt
}

fn comparison_point_of_the_due_check(task: &TaskInJournal) -> Option<String> {
    let Effect::CheckStep {
        comparison_point, ..
    } = task.only_effect()
    else {
        panic!("no step check is due: {:?}", task.effects());
    };
    comparison_point
}

fn decision_point_of(task: &TaskInJournal, reason: AttentionReason) -> DecisionPoint {
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), reason);
    attention_item.matter.decision_point().unwrap().clone()
}

fn requested_skip() -> EventKind {
    EventKind::StepLeaveRequested(StepLeave::Skip)
}

fn requested_return_to(step: &str) -> EventKind {
    EventKind::StepLeaveRequested(StepLeave::Return {
        to: step.to_owned(),
        remark: None,
    })
}

fn closes_as_done(events: &[Event], passed_steps: u64) -> bool {
    matches!(
        kinds(events).last(),
        Some(EventKind::TaskClosed {
            outcome: TaskOutcome::Done,
            steps,
            ..
        }) if *steps == passed_steps
    )
}

#[test]
fn skipped_step_gives_way_to_the_next_one_which_begins_with_a_word_about_it() {
    let mut task = task_on_its_plan();

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered
        ]
    );
    assert_eq!(events[1].occurrence.step.as_deref(), Some("plan"));
    assert_eq!(events[2].occurrence.step.as_deref(), Some("implement"));
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [skipped(&["plan"]), instruction("Реализуй.")]);
    assert_eq!(
        task.render(&prompt),
        "The human skipped step `plan`. Its work may be unfinished, and nothing checked it.\n\
         \n\
         Task: Подписка с курсором\n\
         \n\
         Реализуй."
    );
}

#[test]
fn steps_skipped_one_after_another_are_named_together() {
    let mut task = task_on_its_plan();
    task.handle(skip());

    task.handle(skip());

    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [
            skipped(&["plan", "implement"]),
            instruction("Покажи результат.")
        ]
    );
    assert!(
        task.render(&prompt)
            .starts_with("The human skipped these steps: `plan`, `implement`. ")
    );
}

#[test]
fn closed_task_leaves_no_step() {
    let mut task = task_on_its_plan();
    task.handle(TaskCommand::Abandon);

    for command in [skip(), return_to("plan")] {
        assert_eq!(
            task.try_handle(command).unwrap_err(),
            TaskCommandRefusal::TaskClosed { task: TASK_NUMBER }
        );
    }
}

#[test]
fn step_is_started_over_with_all_its_attempts() {
    let mut task = task_in_its_gate();
    task.finish_the_gate(false);

    let events = task.handle(return_to("implement"));

    assert_eq!(
        kinds(&events),
        [
            requested_return_to("implement"),
            EventKind::StepReturned {
                to: "implement".to_owned()
            },
            EventKind::StepEntered,
        ]
    );
    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [
            returned("implement", "implement", Vec::new()),
            instruction("Реализуй.")
        ]
    );
    assert!(
        task.render(&prompt)
            .starts_with("The human told the harness to start step `implement` over.\n\n")
    );
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(gate_attempt_of(&task), 1);
    task.finish_the_gate(false);
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn task_returns_to_a_step_it_passed() {
    let mut task = task_under_review();

    task.handle(return_to("plan"));

    assert_eq!(current_step_of(&task), Some("plan"));
    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [
            returned("review", "plan", Vec::new()),
            instruction("Составь план.")
        ]
    );
    assert!(
        task.render(&prompt)
            .starts_with("The human returned the task from step `review` to step `plan`.\n\n")
    );
}

#[test]
fn task_returns_to_a_step_it_skipped() {
    let mut task = task_on_its_plan();
    task.handle(skip());

    task.handle(return_to("plan"));

    assert_eq!(current_step_of(&task), Some("plan"));
    assert_eq!(
        notes_of_the_due_turn(&task),
        [
            returned("implement", "plan", Vec::new()),
            instruction("Составь план.")
        ]
    );
}

#[test]
fn return_does_not_lose_the_word_about_an_earlier_skipped_step() {
    let mut task = task_on_its_plan();
    task.handle(skip());

    task.handle(return_to("implement"));

    assert_eq!(
        notes_of_the_due_turn(&task),
        [
            skipped(&["plan"]),
            returned("implement", "implement", Vec::new()),
            instruction("Реализуй.")
        ]
    );
}

#[test]
fn task_does_not_return_to_a_step_it_has_not_reached() {
    let mut task = task_on_its_implement();

    for step in ["review", "deploy"] {
        let refusal = task.try_handle(return_to(step)).unwrap_err();

        assert_eq!(
            refusal.to_string(),
            format!(
                "task 1 cannot return to step `{step}`, only to one of these: `plan`, `implement`"
            )
        );
    }
    assert_eq!(current_step_of(&task), Some("implement"));
}

#[test]
fn step_is_left_only_after_its_turn_has_ended() {
    let mut task = task_on_its_plan();
    let turn = task.start_the_due_turn();

    let events = task.handle(skip());

    assert_eq!(kinds(&events), [requested_skip(), EventKind::TurnStopped]);
    assert_eq!(task.effects(), [Effect::CancelTurn { turn }]);
    assert_eq!(current_step_of(&task), Some("plan"));

    let events = task.end_turn(turn);

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::TurnEnded { .. },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    ));
    assert_eq!(current_step_of(&task), Some("implement"));
}

#[test]
fn ready_signal_of_a_turn_being_left_starts_no_gate() {
    for signalled_before_the_request in [true, false] {
        let mut task = task_on_its_implement();
        let turn = task.start_the_due_turn();
        let ready_signal = TaskCommand::SignalReady(ReadySignal::FromAgent { turn });
        if signalled_before_the_request {
            task.handle(ready_signal);
            task.handle(return_to("plan"));
        } else {
            task.handle(return_to("plan"));
            task.handle(ready_signal);
        }

        let events = task.end_turn(turn);

        assert!(matches!(
            &kinds(&events)[..],
            [
                EventKind::TurnEnded { .. },
                EventKind::StepReturned { .. },
                EventKind::StepEntered,
            ]
        ));
        assert_eq!(current_step_of(&task), Some("plan"));
    }
}

#[test]
fn human_does_not_signal_ready_a_step_that_is_being_left() {
    let mut task = task_on_its_plan();
    task.start_the_due_turn();
    task.handle(skip());

    assert_eq!(
        task.try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman))
            .unwrap_err(),
        TaskCommandRefusal::NotAwaitingReadySignal { task: TASK_NUMBER }
    );
}

#[test]
fn gate_of_a_step_being_left_is_cancelled() {
    let mut task = task_in_its_gate();

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::GateCancelled,
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    );
    assert_eq!(current_step_of(&task), Some("review"));
}

#[test]
fn quick_check_of_a_step_being_left_is_cancelled() {
    let mut task = task_with_a_ready_copy(QUICK_CHECK, THREE_STEPS);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    task.turn_of_the_due_quick_check();

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::CheckCancelled {
                check: CheckKind::Quick
            },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    );
}

#[test]
fn count_of_the_tests_of_a_step_being_left_is_cancelled() {
    let mut task = task_with_a_ready_copy(COUNTED_TESTS, TWO_GATES);
    task.count_the_tests(12);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::CheckCancelled {
                check: CheckKind::TestCount
            },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    );
}

#[test]
fn sync_of_a_step_being_left_is_cancelled() {
    let mut task = step_in_its_sync(APPROVED_STEP_BEFORE_THE_LAST);
    assert!(is_in_its_sync(&task));

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::BranchSyncCancelled,
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    );
}

#[test]
fn restart_of_the_daemon_completes_the_leave_and_keeps_the_words_of_the_cut_turn() {
    let mut task = task_on_its_plan();
    task.queue_message(MessageDelivery::AfterTurn, "Не трогай журнал.");
    task.start_the_due_turn();
    task.handle(skip());

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [
            EventKind::DaemonStarted { keeps_ledger: true },
            PLAIN_INTERRUPTION,
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    );
    assert_eq!(task.effects(), [session_for("implement")]);
    task.open_session_for("implement", "claude");
    let notes = notes_of_the_due_turn(&task);
    assert!(
        matches!(
            &notes[..],
            [
                HarnessNote::StepsSkipped { .. },
                HarnessNote::WordsOfTheInterruptedTurn { messages, .. },
                HarnessNote::Instruction { .. },
            ] if messages.len() == 1
        ),
        "{notes:?}"
    );
}

#[test]
fn preparation_of_the_copy_goes_on_when_the_step_is_skipped() {
    let mut task = TaskInJournal::created_from(THREE_STEPS);

    task.handle(skip());

    assert_eq!(current_step_of(&task), Some("implement"));
    assert_eq!(task.effects(), [Effect::PrepareCopy]);
}

#[test]
fn last_step_skipped_before_its_copy_is_ready_is_checked_after_the_preparation() {
    let mut task = TaskInJournal::created_from(LAST_STEP);

    let events = task.handle(skip());

    assert_eq!(kinds(&events), [requested_skip()]);
    assert_eq!(task.effects(), [Effect::PrepareCopy]);
    task.prepare_the_copy_on_branch(BRANCH);
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    decision_point_of(&task, AttentionReason::BranchNotReady);
}

#[test]
fn base_gate_goes_on_when_the_step_is_skipped() {
    let mut task = task_with_a_ready_copy("", BASE_GATE_BEFORE_THE_WORK);
    let base_gate = Effect::RunBaseGate {
        commands: owned(&["make test"]),
    };
    assert_eq!(task.only_effect(), base_gate);

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            requested_skip(),
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered
        ]
    );
    assert_eq!(task.effects(), [base_gate]);
    task.handle(TaskCommand::RecordBaseGateFinished { passed: true });
    assert_eq!(
        notes_of_the_due_turn(&task),
        [skipped(&["implement"]), instruction("Доделай.")]
    );
}

#[test]
fn step_being_left_is_not_asked_to_leave_again() {
    let mut task = task_on_its_implement();
    let turn = task.start_the_due_turn();
    task.handle(skip());

    for command in [skip(), return_to("plan")] {
        let refusal = task.try_handle(command).unwrap_err();

        assert_eq!(
            refusal.to_string(),
            "task 1 is leaving step `implement` already"
        );
    }

    task.end_turn(turn);
    assert_eq!(current_step_of(&task), Some("review"));
}

#[test]
fn task_is_abandoned_while_it_leaves_a_step() {
    let mut task = task_on_its_plan();
    task.start_the_due_turn();
    task.handle(skip());

    let events = task.handle(TaskCommand::Abandon);

    assert!(matches!(
        &kinds(&events)[..],
        [EventKind::TaskClosed {
            outcome: TaskOutcome::Abandoned,
            ..
        }]
    ));
}

#[test]
fn protected_file_changed_on_a_skipped_step_is_found_on_the_next_one() {
    let mut task = task_with_a_ready_copy(PROTECTED_TESTS, TWO_GATES);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &["tests/journal.rs"]);

    task.handle(skip());

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    assert_eq!(
        comparison_point_of_the_due_check(&task).as_deref(),
        Some(FIRST_COMMIT)
    );
}

#[test]
fn tests_lost_on_a_skipped_step_are_missed_on_the_next_one() {
    let mut task = task_with_a_ready_copy(COUNTED_TESTS, TWO_GATES);
    task.count_the_tests(12);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.count_the_tests(9);
    task.handle(skip());

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.count_the_tests(9);

    let question = decision_point_of(&task, AttentionReason::GateProtection).question;
    assert!(
        question.contains("12") && question.contains('9'),
        "{question}"
    );
}

#[test]
fn skipped_steps_are_not_counted_among_the_passed_ones() {
    let mut task = task_on_its_implement();
    task.handle(skip());

    let events = task.handle(skip());

    assert!(closes_as_done(&events, 1), "{events:?}");
}

#[test]
fn last_step_is_skipped_without_its_gate_and_its_approval() {
    let mut task = last_step_on_its_branch(PROTECTED_TESTS);

    let events = task.handle(skip());

    assert_eq!(kinds(&events), [requested_skip()]);
    let events = task.finish_the_branch_check(branch_with(&[]));
    assert!(matches!(&kinds(&events)[..], [EventKind::BranchChecked(_)]));
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepChecked { .. },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                steps: 0,
                ..
            },
        ]
    ));
}

#[test]
fn human_accepts_a_file_left_uncommitted_by_the_skipped_last_step() {
    let mut task = last_step_on_its_branch("");
    task.handle(skip());

    let events = task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::BranchChecked(_),
            EventKind::AttentionRaised {
                reason: AttentionReason::BranchNotReady
            },
        ]
    ));
    let decision_point = decision_point_of(&task, AttentionReason::BranchNotReady);
    assert_eq!(
        decision_point.question,
        "Files not committed: notes.txt. Accept this and skip step `implement`?"
    );
    assert_eq!(
        decision_point.rationale.as_deref(),
        Some("This is the last step, so nothing looks at this after the skip.")
    );
    task.answer(task.only_attention_item().number, "accept");
    while checks_its_branch(&task) {
        task.finish_the_branch_check(branch_with(&["notes.txt"]));
    }
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["notes.txt"]);
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn skip_on_pause_waits_for_the_human_first_and_only_then_for_the_end_of_the_pause() {
    let mut task = last_step_on_its_branch("");
    task.handle(skip());
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    task.handle(TaskCommand::Pause);

    let waits_only_for_the_pause = task.state().skips_its_last_step_after_the_pause();
    task.answer(task.only_attention_item().number, "accept");

    assert!(!waits_only_for_the_pause);
    assert!(task.state().skips_its_last_step_after_the_pause());
    assert_eq!(task.state().outcome(), None);
}

#[test]
fn rejected_file_cancels_the_skip_and_the_agent_goes_on_with_the_step() {
    let mut task = last_step_on_its_branch("");
    let turn = task.start_the_due_turn();
    task.handle(skip());
    task.end_turn(turn);
    task.finish_the_branch_check(branch_with(&["notes.txt"]));

    let events = task.answer(task.only_attention_item().number, "reject");

    assert!(matches!(
        &kinds(&events)[..],
        [EventKind::AttentionResolved { .. }]
    ));
    let notes = notes_of_the_due_turn(&task);
    assert!(
        matches!(
            &notes[..],
            [
                HarnessNote::Interruption { .. },
                HarnessNote::BranchNotReady { .. }
            ]
        ),
        "{notes:?}"
    );
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_with(&[]));
    assert_eq!(gate_attempt_of(&task), 1);
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    decision_point_of(&task, AttentionReason::Approval);
}

#[test]
fn human_decides_about_protected_files_of_the_skipped_last_step() {
    for (answer, is_skipped) in [("accept", true), ("reject", false)] {
        let mut task = last_step_on_its_branch(PROTECTED_TESTS);
        task.handle(skip());
        task.finish_the_branch_check(branch_with(&[]));

        task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &["tests/journal.rs"], &[]);

        let decision_point = decision_point_of(&task, AttentionReason::GateProtection);
        assert_eq!(
            decision_point.question,
            "Protected files changed: tests/journal.rs. Accept this and skip step `implement`?"
        );
        task.answer(task.only_attention_item().number, answer);
        if is_skipped {
            let events = task.finish_the_branch_check(branch_with(&[]));
            assert!(closes_as_done(&events, 0), "{events:?}");
            assert_eq!(
                task.state().accepted_work().commit.as_deref(),
                Some(COMMIT_OF_THE_CHECK)
            );
        } else {
            assert!(matches!(
                &notes_of_the_due_turn(&task)[..],
                [.., HarnessNote::ProtectedFilesRejected { .. }]
            ));
            assert_eq!(task.state().attempt(), Some(1));
            task.handle(return_to("implement"));
        }
    }
}

#[test]
fn accepted_protected_files_are_what_a_continued_task_is_compared_with() {
    let mut task = task_with_a_ready_copy(PROTECTED_TESTS, LAST_STEP);
    task.handle(skip());
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &["tests/journal.rs"]);

    let events = task.answer(task.only_attention_item().number, "accept");

    assert!(closes_as_done(&events, 0), "{events:?}");
    assert_eq!(
        task.state().accepted_work().commit.as_deref(),
        Some(COMMIT_OF_THE_CHECK)
    );
}

#[test]
fn number_of_the_tests_does_not_hold_the_skip_of_the_last_step() {
    let mut task = task_with_a_ready_copy(PROTECTED_AND_COUNTED_TESTS, LAST_STEP);
    task.count_the_tests(12);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.count_the_tests(9);
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &[]);
    decision_point_of(&task, AttentionReason::Approval);

    let events = task.handle(skip());

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepLeaveRequested(StepLeave::Skip),
            EventKind::AttentionResolved { choice: None, .. },
        ]
    ));
    let events = task.finish_the_step_check(COMMIT_OF_THE_CHECK, &[]);
    assert!(closes_as_done(&events, 0), "{events:?}");
    assert_eq!(task.state().accepted_work().tests, Some(12));
}

#[test]
fn rejected_skip_leaves_the_used_up_attempt_behind() {
    let mut task = task_with_a_ready_copy(PROTECTED_TESTS, LAST_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(false);
    decision_point_of(&task, AttentionReason::AttemptCeiling);
    task.handle(skip());
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &["tests/journal.rs"]);

    task.answer(task.only_attention_item().number, "reject");

    assert!(matches!(
        &notes_of_the_due_turn(&task)[..],
        [
            HarnessNote::GateFailure { attempt: 1, .. },
            HarnessNote::ProtectedFilesRejected { .. },
        ]
    ));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(gate_attempt_of(&task), 2);
    task.finish_the_gate(false);
    decision_point_of(&task, AttentionReason::AttemptCeiling);
}

#[test]
fn rejected_skip_of_a_step_under_review_does_not_repeat_the_number_of_its_attempt() {
    let mut task = task_with_a_ready_copy(PROTECTED_TESTS, LAST_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &[]);
    task.handle(skip());
    task.finish_the_step_check(COMMIT_OF_THE_CHECK, &["tests/journal.rs"]);

    task.answer(task.only_attention_item().number, "reject");

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(gate_attempt_of(&task), 2);
}

#[test]
fn skipped_last_step_still_brings_its_branch_up_to_date() {
    let mut task = step_in_its_sync(LAST_STEP);

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [requested_skip(), EventKind::BranchSyncCancelled]
    );
    task.finish_the_branch_check(branch_behind());
    task.finish_the_sync(FinishedSync::Synchronized {
        commit: "d00d".to_owned(),
    });
    task.finish_the_branch_check(branch_with(&[]));
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn stopped_sync_cancels_the_skip_and_leaves_the_step_standing() {
    let mut task = step_in_its_sync(LAST_STEP);
    task.handle(TaskCommand::Stop);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    let turn = task.start_the_due_turn();
    task.handle(skip());
    task.end_turn(turn);
    task.finish_the_branch_check(branch_behind());
    assert!(is_in_its_sync(&task));

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(kinds(&events), [EventKind::BranchSyncCancelled]);
    assert_eq!(task.effects(), []);
    task.handle(skip());
    assert!(checks_its_branch(&task));
}

#[test]
fn restart_during_the_checks_of_the_skip_goes_on_with_them() {
    let mut task = last_step_on_its_branch("");
    task.handle(skip());
    task.finish_the_branch_check(branch_with(&[]));

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn last_step_is_not_skipped_over_a_message_nobody_has_read() {
    let mut task = last_step_on_its_branch("");
    let turn = task.start_the_due_turn();
    let message = task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");

    assert_eq!(
        task.try_handle(skip()).unwrap_err(),
        TaskCommandRefusal::MessagesNotReadYet {
            task: TASK_NUMBER,
            messages: 1,
        }
    );

    task.handle(TaskCommand::RemoveMessage { message });
    task.handle(skip());
    task.end_turn(turn);
    assert!(checks_its_branch(&task));
}

#[test]
fn message_sent_during_the_checks_of_the_skip_goes_to_the_agent_instead() {
    let mut task = last_step_on_its_branch("");
    task.handle(skip());
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");

    task.finish_the_branch_check(branch_with(&[]));

    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [instruction("Реализуй.")]);
    assert_eq!(prompt.messages.len(), 1);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_with(&[]));
    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn message_sent_while_the_turn_is_being_stopped_goes_to_the_agent_instead_of_the_skip() {
    let mut task = task_with_a_ready_copy("", LAST_STEP);
    let turn = task.start_the_due_turn();
    task.handle(skip());
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");

    task.end_turn(turn);

    let prompt = task.due_prompt();
    assert!(matches!(
        &prompt.notes[..],
        [HarnessNote::Interruption { .. }]
    ));
    assert_eq!(prompt.messages.len(), 1);
}

#[test]
fn question_and_permission_request_of_the_left_step_are_closed_at_once() {
    let mut task = task_on_its_plan();
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::AskHuman {
        turn,
        question: AgentQuestion {
            question: "Какой формат?".to_owned(),
            options: owned(&["json", "toml"]),
            recommended: None,
            rationale: None,
        },
    });
    task.handle(TaskCommand::RequestPermission {
        turn,
        request: PermissionRequest {
            request: "permission-1".to_owned(),
            description: "Write outside.txt".to_owned(),
            options: Vec::new(),
        },
    });
    assert_eq!(task.state().attention_items().len(), 2);

    let events = task.handle(skip());

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepLeaveRequested(StepLeave::Skip),
            EventKind::AttentionResolved {
                choice: None,
                text: None,
                ..
            },
            EventKind::AttentionResolved {
                choice: None,
                text: None,
                ..
            },
            EventKind::TurnStopped,
        ]
    ));
    let events = task.end_turn(turn);
    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::TurnEnded { .. },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    ));
    assert_eq!(
        notes_of_the_due_turn(&task),
        [skipped(&["plan"]), instruction("Реализуй.")]
    );
}

#[test]
fn unsent_words_of_the_human_go_with_the_first_turn_of_the_next_step() {
    let mut task = task_on_its_plan();
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::AskHuman {
        turn,
        question: AgentQuestion {
            question: "Какой формат?".to_owned(),
            options: owned(&["json", "toml"]),
            recommended: None,
            rationale: None,
        },
    });
    task.handle(TaskCommand::AnswerAttention {
        attention: task.only_attention_item().number,
        answer: AttentionAnswer::Text("Только json.".to_owned()),
    });
    task.queue_message(MessageDelivery::AfterTurn, "Не трогай журнал.");

    task.handle(skip());
    task.end_turn(turn);

    let TurnPrompt {
        notes,
        answers,
        messages,
    } = task.due_prompt();
    assert_eq!(notes, [skipped(&["plan"]), instruction("Реализуй.")]);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].answer, "Только json.");
    assert_eq!(messages.len(), 1);
}

#[test]
fn return_carries_the_remarks_of_the_review_and_of_the_command() {
    let mut task = task_under_review();
    task.handle(TaskCommand::AddRemark(remark("Нет теста на обрыв.")));

    task.handle(return_to_with_a_remark("implement", "Начни с журнала."));

    assert_eq!(task.state().remarks(), []);
    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [
            returned(
                "review",
                "implement",
                vec![remark("Нет теста на обрыв."), remark("Начни с журнала.")]
            ),
            instruction("Реализуй."),
        ]
    );
    assert_eq!(
        task.render(&prompt),
        "The human returned the task from step `review` to step `implement`.\n\
         \n\
         Remarks:\n\
         1. Нет теста на обрыв.\n\
         2. Начни с журнала.\n\
         \n\
         Task: Подписка с курсором\n\
         \n\
         Реализуй."
    );
}

#[test]
fn second_return_keeps_the_remarks_the_agent_has_not_read() {
    let mut task = task_on_its_implement();
    task.handle(return_to_with_a_remark("implement", "Начни с журнала."));

    task.handle(return_to_with_a_remark("plan", "И поправь план."));

    assert_eq!(
        notes_of_the_due_turn(&task)[0],
        returned(
            "implement",
            "plan",
            vec![remark("Начни с журнала."), remark("И поправь план.")]
        )
    );
}

#[test]
fn return_asked_by_the_human_does_not_spend_the_returns_of_the_step() {
    let mut task = task_under_review();
    task.handle(TaskCommand::RejectStep);
    decision_point_of(&task, AttentionReason::ReturnCeiling);

    let events = task.handle(return_to("implement"));

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepLeaveRequested(StepLeave::Return { .. }),
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepReturned { .. },
            EventKind::StepEntered,
        ]
    ));
    let events = task.handle(TaskCommand::Abandon);
    assert!(matches!(
        &kinds(&events)[..],
        [EventKind::TaskClosed { returns: 1, .. }]
    ));
}

#[test]
fn return_asked_by_the_human_leaves_the_allowed_return_for_the_review() {
    let mut task = task_with_a_ready_copy(
        "",
        &THREE_STEPS.replace("max_returns = 0", "max_returns = 1"),
    );
    for command in [return_to("implement"), TaskCommand::RejectStep] {
        while current_step_of(&task) != Some("review") {
            task.run_a_turn_with_the_ready_signal_of_the_agent();
            if matches!(task.only_effect(), Effect::RunGate { .. }) {
                task.finish_the_gate(true);
            }
        }
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.handle(command);
        assert_eq!(current_step_of(&task), Some("implement"));
    }
}

#[test]
fn ready_signal_of_the_human_at_the_ceiling_runs_the_gate_without_the_agent() {
    let mut task = task_at_its_attempt_ceiling();
    decision_point_of(&task, AttentionReason::AttemptCeiling);

    let events = task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::ReadySignalled { .. },
            EventKind::AttentionResolved { choice: None, .. },
        ]
    ));
    assert_eq!(gate_attempt_of(&task), 3);
    task.finish_the_gate(true);
    assert_eq!(current_step_of(&task), Some("review"));
}

#[test]
fn red_gate_after_the_ceiling_stops_at_the_ceiling_again() {
    let mut task = task_at_its_attempt_ceiling();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    task.finish_the_gate(false);

    let decision_point = decision_point_of(&task, AttentionReason::AttemptCeiling);
    assert!(
        decision_point.question.contains("failed on attempt 3"),
        "{}",
        decision_point.question
    );
    task.answer(task.only_attention_item().number, "continue");
    for attempt in [4, 5] {
        assert_eq!(task.state().attention_items(), []);
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        assert_eq!(gate_attempt_of(&task), attempt);
        task.finish_the_gate(false);
    }
    decision_point_of(&task, AttentionReason::AttemptCeiling);
}
