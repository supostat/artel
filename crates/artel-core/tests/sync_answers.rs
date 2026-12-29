mod task_in_journal;

use artel_core::attention::{AttentionAnswer, DecisionPoint};
use artel_core::task::{Effect, HarnessNote, ReadySignal, Remark, TaskCommand, TaskCommandRefusal};
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckedBranch, Event, EventKind, FinishedSync,
    MessageDelivery, StepMode, SyncMethod, SyncPolicy, TaskOutcome,
};
use task_in_journal::{DemoProject, TaskInJournal, kinds, owned};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const MAIN_COMMIT: &str = "abc123";
const LATER_MAIN_COMMIT: &str = "def456";
const APPROVED_COMMIT: &str = "b000000000000000000000000000000000000000";
const COMMIT_AFTER_THE_SYNC: &str = "c000000000000000000000000000000000000000";

const ASK_BEFORE_A_SYNC: &str = "sync = \"ask\"\n";
const PROTECTED_TESTS: &str = "[gate]\nprotect = [\"tests/**\"]\n";
const COUNTED_TESTS: &str = "[gate]\ncount = \"make count\"\n";

const LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
"#;

const APPROVED_LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
approve = true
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

fn task_in_the_check_of_its_branch(project_config: &str, template: &str) -> TaskInJournal {
    signalled(TaskInJournal::created_in(
        DemoProject::with_config_and_feature_template(project_config, template),
    ))
}

fn signalled(mut task: TaskInJournal) -> TaskInJournal {
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_asked_about_its_lag(template: &str) -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_branch(ASK_BEFORE_A_SYNC, template);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let attention = number_of_the_question_about_the_lag(&task);
    (task, attention)
}

fn task_under_approval(project_config: &str) -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_branch(project_config, APPROVED_LAST_STEP);
    let attention = bring_to_the_approval(&mut task);
    (task, attention)
}

fn bring_to_the_approval(task: &mut TaskInJournal) -> u64 {
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(APPROVED_COMMIT, &[], &[]);
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), AttentionReason::Approval);
    attention_item.number
}

fn approved_task(project_config: &str) -> TaskInJournal {
    let (mut task, attention) = task_under_approval(project_config);
    task.answer(attention, "approve");
    task
}

fn approved_task_in_its_sync() -> TaskInJournal {
    let mut task = approved_task("");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task
}

fn task_stopped_by_conflicts() -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_branch("", LAST_STEP);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    for _ in 0..2 {
        task.finish_the_sync(conflict());
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    }
    task.finish_the_sync(conflict());
    let attention = number_of_the_question_about(&task, AttentionReason::BranchNotReady);
    (task, attention)
}

fn dialog_stopped_with(checked_branch: CheckedBranch) -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_branch("", LAST_STEP);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    task.finish_the_branch_check(checked_branch);
    let attention = number_of_the_question_about(&task, AttentionReason::BranchNotReady);
    (task, attention)
}

fn number_of_the_question_about(task: &TaskInJournal, reason: AttentionReason) -> u64 {
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), reason);
    attention_item.number
}

fn number_of_the_question_about_the_lag(task: &TaskInJournal) -> u64 {
    number_of_the_question_about(task, AttentionReason::BranchBehind)
}

fn decision_point_of(task: &TaskInJournal) -> DecisionPoint {
    task.only_attention_item()
        .matter
        .decision_point()
        .unwrap()
        .clone()
}

fn asks_for_the_approval(task: &TaskInJournal) -> bool {
    task.only_attention_item().matter.reason() == AttentionReason::Approval
}

fn ready_branch() -> CheckedBranch {
    CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        commits: vec![BranchCommit {
            commit: "c0ffee".to_owned(),
            author: "Agent".to_owned(),
            subject: "Add the cursor".to_owned(),
            earlier: false,
        }],
        ..CheckedBranch::default()
    }
}

fn branch_behind(main_commit: &str) -> CheckedBranch {
    CheckedBranch {
        lag: Some(BranchLag {
            main_commit: main_commit.to_owned(),
            commits_behind: 2,
        }),
        ..ready_branch()
    }
}

fn with_a_left_file(checked_branch: CheckedBranch) -> CheckedBranch {
    CheckedBranch {
        uncommitted: owned(&["notes.txt"]),
        ..checked_branch
    }
}

fn synchronized() -> FinishedSync {
    FinishedSync::Synchronized {
        commit: "decade".to_owned(),
    }
}

fn conflict() -> FinishedSync {
    FinishedSync::Undone {
        conflicting_files: owned(&["src/cursor.rs"]),
        timed_out: false,
    }
}

fn sync_with(method: SyncMethod, main_commit: &str) -> Effect {
    Effect::SynchronizeBranch {
        step: "implement".to_owned(),
        method,
        main_commit: main_commit.to_owned(),
    }
}

fn check_of_the_branch() -> Effect {
    Effect::CheckBranch {
        step: "implement".to_owned(),
    }
}

fn gate_attempt_of(task: &TaskInJournal) -> u64 {
    let Effect::RunGate { attempt, .. } = task.only_effect() else {
        panic!("no gate is due: {:?}", task.effects());
    };
    attempt
}

fn closes_as_done(events: &[Event]) -> bool {
    kinds(events).iter().any(|kind| {
        matches!(
            kind,
            EventKind::TaskClosed {
                outcome: TaskOutcome::Done,
                ..
            }
        )
    })
}

fn assert_that_the_approval_is_asked_for_again(mut task: TaskInJournal) {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert!(asks_for_the_approval(&task));
}

#[test]
fn project_that_asks_gets_a_question_before_the_sync() {
    let mut task = task_in_the_check_of_its_branch(ASK_BEFORE_A_SYNC, LAST_STEP);

    let events = task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    let EventKind::TaskCreated { sync, .. } = &task.events()[0].occurrence.kind else {
        panic!("{:?}", task.events()[0]);
    };
    assert_eq!(*sync, Some(SyncPolicy::Ask));
    assert_eq!(
        kinds(&events),
        [
            EventKind::BranchChecked(branch_behind(MAIN_COMMIT)),
            EventKind::AttentionRaised {
                reason: AttentionReason::BranchBehind,
            },
        ]
    );
    assert_eq!(task.effects(), []);
    let decision_point = decision_point_of(&task);
    assert_eq!(
        decision_point.question,
        "Branch `task/1-podpiska-s-kursorom` is 2 commits behind the main branch. \
         Bring it up to date before step `implement` goes on?"
    );
    let options: Vec<&str> = decision_point
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(options, ["rebase", "merge", "continue", "abandon"]);
    assert_eq!(decision_point.recommended, None);
    assert_eq!(
        decision_point.rationale.as_deref(),
        Some("The project says `sync = \"ask\"`, so the harness does not choose by itself.")
    );
}

#[test]
fn question_counts_a_single_commit_as_one() {
    let mut task = task_in_the_check_of_its_branch(ASK_BEFORE_A_SYNC, LAST_STEP);

    task.finish_the_branch_check(CheckedBranch {
        lag: Some(BranchLag {
            main_commit: MAIN_COMMIT.to_owned(),
            commits_behind: 1,
        }),
        ..ready_branch()
    });

    let question = decision_point_of(&task).question;
    assert!(
        question.contains("is 1 commit behind the main branch."),
        "{question}"
    );
}

#[test]
fn chosen_method_brings_the_branch_up_to_date_before_the_gate() {
    for (answer, method) in [("rebase", SyncMethod::Rebase), ("merge", SyncMethod::Merge)] {
        let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);

        task.answer(attention, answer);
        let effect_after_the_answer = task.only_effect();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
        let sync = task.only_effect();
        task.finish_the_sync(synchronized());
        task.finish_the_branch_check(ready_branch());

        assert_eq!(effect_after_the_answer, check_of_the_branch());
        assert_eq!(sync, sync_with(method, MAIN_COMMIT));
        assert_eq!(gate_attempt_of(&task), 1);
    }
}

#[test]
fn chosen_method_takes_in_what_the_main_branch_got_while_the_human_thought() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
    task.answer(attention, "merge");

    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Merge, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn chosen_method_is_not_asked_about_again_while_the_main_branch_stands() {
    for main_commit in [MAIN_COMMIT, LATER_MAIN_COMMIT] {
        let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
        task.answer(attention, "merge");
        task.finish_the_branch_check(branch_behind(main_commit));
        for _ in 0..2 {
            task.finish_the_sync(conflict());
            task.run_a_turn_with_the_ready_signal_of_the_agent();
            task.finish_the_branch_check(branch_behind(main_commit));
        }
        let sync = task.only_effect();

        task.finish_the_sync(conflict());

        assert_eq!(sync, sync_with(SyncMethod::Merge, main_commit));
        number_of_the_question_about(&task, AttentionReason::BranchNotReady);
    }
}

#[test]
fn next_move_of_the_main_branch_asks_about_the_method_again() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
    task.answer(attention, "merge");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_sync(conflict());
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    number_of_the_question_about_the_lag(&task);
}

#[test]
fn branch_goes_on_without_the_sync_until_the_main_branch_moves_again() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);

    let events = task.answer(attention, "continue");
    let attempt_after_the_answer = gate_attempt_of(&task);
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let attempt_on_the_same_commit = gate_attempt_of(&task);
    let refuses_the_commit = task.state().refuses_the_sync_with(MAIN_COMMIT);
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: attention,
            choice: Some("continue".to_owned()),
            text: None,
        }]
    );
    assert_eq!(attempt_after_the_answer, 1);
    assert_eq!(attempt_on_the_same_commit, 2);
    assert!(refuses_the_commit);
    assert!(!task.state().refuses_the_sync_with(LATER_MAIN_COMMIT));
    number_of_the_question_about_the_lag(&task);
}

#[test]
fn chosen_sync_is_not_a_refusal() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);

    task.answer(attention, "rebase");

    assert!(!task.state().refuses_the_sync_with(MAIN_COMMIT));
}

#[test]
fn abandoned_task_with_a_branch_behind_is_closed() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);

    task.answer(attention, "abandon");

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn answer_that_the_question_does_not_offer_is_refused() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option("accept"),
        })
        .unwrap_err();

    assert!(
        matches!(refusal, TaskCommandRefusal::NoSuchOption { .. }),
        "{refusal}"
    );
}

#[test]
fn message_waits_for_the_answer_and_the_answer_holds_after_it_is_read() {
    for (answer, expected_effect) in [
        ("rebase", sync_with(SyncMethod::Rebase, MAIN_COMMIT)),
        (
            "continue",
            Effect::RunGate {
                step: "implement".to_owned(),
                attempt: 1,
                commands: owned(&["make test"]),
            },
        ),
    ] {
        let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
        task.queue_message(MessageDelivery::AfterTurn, "Добавь пример.");
        let effects_before_the_answer = task.effects();

        task.answer(attention, answer);
        let prompt = task.due_prompt();
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

        assert_eq!(effects_before_the_answer, []);
        assert_eq!(prompt.notes, [HarnessNote::ReadySignalDropped]);
        assert_eq!(prompt.messages.len(), 1);
        assert_eq!(task.effects(), [expected_effect]);
    }
}

#[test]
fn question_about_the_lag_is_answered_after_a_restart() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
    let question_before = decision_point_of(&task);

    let events = task.restart_the_daemon();
    let question_after = decision_point_of(&task);
    task.answer(attention, "merge");
    task.restart_the_daemon();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(question_after, question_before);
    assert_eq!(task.effects(), [sync_with(SyncMethod::Merge, MAIN_COMMIT)]);
}

#[test]
fn chosen_sync_cut_short_by_a_restart_starts_over_without_a_question() {
    let (mut task, attention) = task_asked_about_its_lag(LAST_STEP);
    task.answer(attention, "merge");
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    task.restart_the_daemon();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Merge, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn step_before_the_last_is_asked_about_the_lag_before_its_approval() {
    let (mut task, attention) = task_asked_about_its_lag(APPROVED_STEP_BEFORE_THE_LAST);

    task.answer(attention, "continue");
    let approval = number_of_the_question_about(&task, AttentionReason::Approval);
    let events = task.answer(approval, "approve");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert!(kinds(&events).contains(&EventKind::StepPassed));
    assert!(matches!(task.only_effect(), Effect::CheckStep { .. }));
}

#[test]
fn accepted_conflict_leaves_out_only_this_commit_of_the_main_branch() {
    for (main_commit, expected_effect) in [
        (
            MAIN_COMMIT,
            Effect::RunGate {
                step: "implement".to_owned(),
                attempt: 1,
                commands: owned(&["make test"]),
            },
        ),
        (
            LATER_MAIN_COMMIT,
            sync_with(SyncMethod::Rebase, LATER_MAIN_COMMIT),
        ),
    ] {
        let (mut task, attention) = task_stopped_by_conflicts();

        task.answer(attention, "accept");
        let effect_after_the_answer = task.only_effect();
        task.finish_the_branch_check(branch_behind(main_commit));

        assert_eq!(effect_after_the_answer, check_of_the_branch());
        assert!(task.state().refuses_the_sync_with(MAIN_COMMIT));
        assert_eq!(task.effects(), [expected_effect]);
    }
}

#[test]
fn accepted_files_leave_out_the_sync_that_the_question_names() {
    let (mut task, attention) = dialog_stopped_with(with_a_left_file(branch_behind(MAIN_COMMIT)));
    let question = decision_point_of(&task).question;

    task.answer(attention, "accept");
    task.finish_the_branch_check(with_a_left_file(branch_behind(MAIN_COMMIT)));

    assert_eq!(
        question,
        "Files not committed: notes.txt. \
         The branch is 2 commits behind the main branch and stays so if you accept this. \
         Accept this and go on with step `implement`?"
    );
    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn copy_accepted_off_its_branch_is_neither_asked_about_again_nor_synchronized() {
    for (current_branch, unfinished_operation) in [
        (Some("experiment"), None),
        (None, None),
        (None, Some("rebase")),
        (Some(BRANCH), Some("merge")),
    ] {
        let copy_off_its_branch = |main_commit| CheckedBranch {
            current_branch: current_branch.map(str::to_owned),
            unfinished_operation: unfinished_operation.map(str::to_owned),
            ..branch_behind(main_commit)
        };
        let (mut task, attention) = dialog_stopped_with(copy_off_its_branch(MAIN_COMMIT));

        task.answer(attention, "accept");
        task.finish_the_branch_check(copy_off_its_branch(LATER_MAIN_COMMIT));

        assert_eq!(gate_attempt_of(&task), 1);
    }
}

#[test]
fn copy_back_on_its_branch_is_synchronized_again() {
    let (mut task, attention) = dialog_stopped_with(CheckedBranch {
        current_branch: Some("experiment".to_owned()),
        ..branch_behind(MAIN_COMMIT)
    });
    task.answer(attention, "accept");

    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Rebase, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn approved_last_step_is_checked_once_more_and_ends_without_another_gate() {
    let (mut task, attention) = task_under_approval("");

    let events_of_the_approval = task.answer(attention, "approve");
    let effect_after_the_approval = task.only_effect();
    let last_events = task.finish_the_branch_check(ready_branch());

    assert_eq!(
        kinds(&events_of_the_approval),
        [
            EventKind::StepApproved,
            EventKind::AttentionResolved {
                raised: attention,
                choice: None,
                text: None,
            },
        ]
    );
    assert_eq!(effect_after_the_approval, check_of_the_branch());
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn approval_holds_after_a_clean_sync_and_a_green_gate() {
    let mut task = approved_task_in_its_sync();
    let sync = task.only_effect();
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);

    let last_events = task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert_eq!(sync, sync_with(SyncMethod::Rebase, MAIN_COMMIT));
    assert_eq!(attempt, 2);
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn approval_gives_one_sync_however_fast_the_main_branch_is() {
    let mut task = approved_task_in_its_sync();
    task.finish_the_sync(synchronized());

    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(gate_attempt_of(&task), 2);
}

#[test]
fn approval_moves_the_comparison_point_at_once() {
    let mut task = approved_task_in_its_sync();
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);

    let Effect::CheckStep {
        comparison_point, ..
    } = task.only_effect()
    else {
        panic!("no step check is due: {:?}", task.effects());
    };

    assert_eq!(comparison_point.as_deref(), Some(APPROVED_COMMIT));
}

#[test]
fn approval_moves_the_known_number_of_tests_at_once() {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        COUNTED_TESTS,
        APPROVED_LAST_STEP,
    ));
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.count_the_tests(12);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.count_the_tests(10);
    task.finish_the_last_step_check(APPROVED_COMMIT, &[], &[]);
    let question = decision_point_of(&task).question;
    let approval = number_of_the_question_about(&task, AttentionReason::Approval);

    task.answer(approval, "approve");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.count_the_tests(10);
    task.finish_the_sync(synchronized());
    task.count_the_tests(10);
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.count_the_tests(10);
    let last_events = task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert!(question.contains("12"), "{question}");
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn new_finding_after_the_sync_is_shown_to_the_human_who_approved() {
    let mut task = approved_task(PROTECTED_TESTS);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);

    task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &["tests/login.rs"], &[]);

    assert!(asks_for_the_approval(&task));
    let question = decision_point_of(&task).question;
    assert!(question.contains("tests/login.rs"), "{question}");
}

#[test]
fn accepted_protected_files_are_not_asked_about_again_after_a_clean_sync() {
    let mut task = task_in_the_check_of_its_branch(PROTECTED_TESTS, LAST_STEP);
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(APPROVED_COMMIT, &["tests/login.rs"], &[]);
    let attention = number_of_the_question_about(&task, AttentionReason::GateProtection);

    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    let last_events = task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn accepted_file_of_the_gate_is_followed_by_a_check_of_the_lag() {
    let mut task = task_in_the_check_of_its_branch("", LAST_STEP);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(APPROVED_COMMIT, &[], &["report.txt"]);
    let attention = number_of_the_question_about(&task, AttentionReason::BranchNotReady);

    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(task.effects(), [sync_with(SyncMethod::Rebase, MAIN_COMMIT)]);
}

#[test]
fn conflict_burns_the_approval() {
    let mut task = approved_task_in_its_sync();

    task.finish_the_sync(conflict());

    assert_that_the_approval_is_asked_for_again(task);
}

#[test]
fn conflict_accepted_by_the_human_burns_the_approval_too() {
    let (mut task, approval) = task_under_approval("");
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    task.answer(approval, "approve");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_sync(conflict());
    let attention = number_of_the_question_about(&task, AttentionReason::BranchNotReady);

    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert_eq!(attempt, 2);
    assert!(asks_for_the_approval(&task));
}

#[test]
fn remarks_written_before_the_approval_do_not_come_back_when_it_burns() {
    let (mut task, approval) = task_under_approval("");
    task.handle(TaskCommand::AddRemark(Remark {
        text: "Можно короче.".to_owned(),
        place: None,
    }));
    task.answer(approval, "approve");

    task.finish_the_branch_check(with_a_left_file(ready_branch()));

    assert_eq!(task.state().remarks(), []);
}

#[test]
fn file_left_after_the_approval_burns_it() {
    let mut task = approved_task("");

    task.finish_the_branch_check(with_a_left_file(ready_branch()));

    assert_that_the_approval_is_asked_for_again(task);
}

#[test]
fn red_gate_after_the_sync_burns_the_approval() {
    let mut task = approved_task_in_its_sync();
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());

    task.finish_the_gate(false);

    assert_that_the_approval_is_asked_for_again(task);
}

#[test]
fn message_read_after_the_approval_burns_it() {
    let mut task = approved_task("");
    task.queue_message(MessageDelivery::AfterTurn, "Добавь пример.");

    let events = task.finish_the_branch_check(ready_branch());

    assert!(!closes_as_done(&events), "{:?}", kinds(&events));
    assert_eq!(task.due_prompt().notes, [HarnessNote::ReadySignalDropped]);
    assert_that_the_approval_is_asked_for_again(task);
}

#[test]
fn stop_of_the_sync_after_the_approval_burns_it() {
    let mut task = approved_task_in_its_sync();
    task.handle(TaskCommand::Stop);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    task.finish_the_branch_check(ready_branch());
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert_eq!(attempt, 2);
    assert!(asks_for_the_approval(&task));
}

#[test]
fn approval_holds_across_a_restart() {
    let mut task = approved_task("");
    task.restart_the_daemon();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.restart_the_daemon();
    task.handle(TaskCommand::RecordBranchSync(FinishedSync::Stopped));

    let events = task.finish_the_branch_check(ready_branch());

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
}

#[test]
fn refused_sync_after_the_approval_ends_the_task_without_another_gate() {
    let mut task = approved_task(ASK_BEFORE_A_SYNC);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let attention = number_of_the_question_about_the_lag(&task);

    let events = task.answer(attention, "continue");

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
    assert!(task.state().refuses_the_sync_with(MAIN_COMMIT));
}

#[test]
fn chosen_sync_after_the_approval_runs_the_gate_again_and_keeps_the_approval() {
    let mut task = approved_task(ASK_BEFORE_A_SYNC);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let attention = number_of_the_question_about_the_lag(&task);
    task.answer(attention, "rebase");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);

    let last_events = task.finish_the_last_step_check(COMMIT_AFTER_THE_SYNC, &[], &[]);

    assert_eq!(attempt, 2);
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn task_of_an_old_journal_ends_right_after_the_approval() {
    let mut task = signalled(TaskInJournal::created_before_the_sync_was_recorded(
        APPROVED_LAST_STEP,
    ));
    let attention = bring_to_the_approval(&mut task);

    let events = task.answer(attention, "approve");

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
}
