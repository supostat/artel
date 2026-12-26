mod task_in_journal;

use artel_core::attention::DecisionOption;
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand};
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckedBranch, Event, EventKind, FinishedSync,
    MessageDelivery, SyncMethod, TaskOutcome,
};
use task_in_journal::{DemoProject, TaskInJournal, kinds, owned};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const MAIN_COMMIT: &str = "abc123";
const LATER_MAIN_COMMIT: &str = "def456";
const CHECKED_COMMIT: &str = "b000000000000000000000000000000000000000";
const TESTS_BEFORE_THE_WORK: u64 = 12;

const COUNTED_TESTS: &str = "[gate]\ncount = \"make count\"\n";
const COUNTED_TESTS_AND_A_QUESTION_ABOUT_THE_SYNC: &str =
    "sync = \"ask\"\n[gate]\ncount = \"make count\"\n";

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

const APPROVED_STEP_WITHOUT_A_GATE_THEN_THE_LAST_ONE: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Спланируй."
approve = true

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
"#;

const SYNC_NAMED_AS_THE_CAUSE: &str = "The tests were not counted right after a sync with the main branch, \
     so its changes may be the cause.";

fn task_with_counted_tests(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task
}

fn signalled(mut task: TaskInJournal) -> TaskInJournal {
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_behind_main(template: &str) -> TaskInJournal {
    let mut task = task_with_counted_tests(COUNTED_TESTS, template);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    let mut task = signalled(task);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task
}

fn task_synchronized_with(tests_before: u64, tests_after: u64) -> TaskInJournal {
    let mut task = task_behind_main(LAST_STEP);
    synchronize_between_counts(&mut task, tests_before, tests_after);
    task
}

fn synchronize_between_counts(task: &mut TaskInJournal, tests_before: u64, tests_after: u64) {
    task.count_the_tests(tests_before);
    task.finish_the_sync(synchronized());
    task.count_the_tests(tests_after);
}

fn task_after_a_conflict_resolved_by_the_agent(template: &str) -> TaskInJournal {
    let mut task = task_behind_main(template);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    task.finish_the_sync(conflict());
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn pass_the_gate_of_a_ready_branch(task: &mut TaskInJournal) {
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(true);
}

fn end_the_last_step_with(task: &mut TaskInJournal, tests: u64) -> Vec<Event> {
    pass_the_gate_of_a_ready_branch(task);
    task.count_the_tests(tests);
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[])
}

fn question_of_the(task: &TaskInJournal, reason: AttentionReason) -> String {
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), reason);
    attention_item
        .matter
        .decision_point()
        .unwrap()
        .question
        .clone()
}

fn question_about_the_tests(task: &TaskInJournal) -> String {
    question_of_the(task, AttentionReason::GateProtection)
}

fn answer_the_only_question(task: &mut TaskInJournal, option: &str) {
    let attention = task.only_attention_item().number;
    task.answer(attention, option);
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

fn synchronized() -> FinishedSync {
    FinishedSync::Synchronized {
        commit: "c0ffee2".to_owned(),
    }
}

fn conflict() -> FinishedSync {
    FinishedSync::Undone {
        conflicting_files: owned(&["src/feed.rs"]),
        timed_out: false,
    }
}

fn sync_with(main_commit: &str) -> Effect {
    Effect::SynchronizeBranch {
        step: "implement".to_owned(),
        method: SyncMethod::Rebase,
        main_commit: main_commit.to_owned(),
    }
}

fn count_is_due() -> Effect {
    Effect::CountTests {
        command: "make count".to_owned(),
    }
}

fn check_of_the_branch() -> Effect {
    Effect::CheckBranch {
        step: "implement".to_owned(),
    }
}

fn gate_attempt_of(task: &TaskInJournal) -> u64 {
    match task.only_effect() {
        Effect::RunGate { attempt, .. } => attempt,
        effect => panic!("no gate is due: {effect:?}"),
    }
}

fn is_done(task: &TaskInJournal) -> bool {
    task.state().outcome() == Some(TaskOutcome::Done)
}

#[test]
fn tests_are_counted_right_before_the_sync_and_right_after_it() {
    let mut task = task_behind_main(LAST_STEP);

    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(12);
    assert_eq!(task.effects(), [sync_with(MAIN_COMMIT)]);
    task.finish_the_sync(synchronized());
    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(12);
    assert_eq!(task.effects(), [check_of_the_branch()]);
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn branch_that_is_not_behind_is_counted_only_after_its_gate() {
    let mut task = task_with_counted_tests(COUNTED_TESTS, LAST_STEP);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    let mut task = signalled(task);

    task.finish_the_branch_check(ready_branch());

    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn tests_removed_in_main_do_not_stop_the_step() {
    let mut task = task_synchronized_with(12, 9);

    let last_events = end_the_last_step_with(&mut task, 9);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn tests_added_in_main_do_not_hide_those_the_agent_removed() {
    let mut task = task_synchronized_with(11, 16);

    end_the_last_step_with(&mut task, 16);

    assert_eq!(
        question_about_the_tests(&task),
        "The number of tests went down: 17 before, 16 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn tests_of_the_agent_are_not_taken_for_those_of_main() {
    let mut task = task_synchronized_with(14, 13);

    let last_events = end_the_last_step_with(&mut task, 13);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn each_sync_of_the_task_moves_the_number_again() {
    let mut task = task_synchronized_with(12, 10);
    pass_the_gate_of_a_ready_branch(&mut task);
    task.count_the_tests(9);
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[]);
    answer_the_only_question(&mut task, DecisionOption::REJECT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    synchronize_between_counts(&mut task, 9, 7);
    end_the_last_step_with(&mut task, 7);

    assert_eq!(
        question_about_the_tests(&task),
        "The number of tests went down: 8 before, 7 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn number_moved_by_the_sync_of_one_step_holds_on_the_next_one() {
    let mut task = task_with_counted_tests(
        COUNTED_TESTS,
        APPROVED_STEP_WITHOUT_A_GATE_THEN_THE_LAST_ONE,
    );
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    let mut task = signalled(task);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    synchronize_between_counts(&mut task, 12, 9);
    task.finish_the_branch_check(ready_branch());
    answer_the_only_question(&mut task, DecisionOption::APPROVE);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let last_events = end_the_last_step_with(&mut task, 9);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn unknown_number_before_the_sync_leaves_the_known_one_and_names_the_sync() {
    let mut task = task_behind_main(LAST_STEP);

    task.fail_to_count_the_tests(Some(1), false, "broken build");
    assert_eq!(task.effects(), [sync_with(MAIN_COMMIT)]);
    task.finish_the_sync(synchronized());
    assert_eq!(task.effects(), [check_of_the_branch()]);
    end_the_last_step_with(&mut task, 9);

    assert_eq!(
        question_about_the_tests(&task),
        format!(
            "The number of tests went down: 12 before, 9 now. {SYNC_NAMED_AS_THE_CAUSE} \
             Accept this and pass step `implement`?"
        )
    );
}

#[test]
fn unknown_number_after_the_sync_leaves_the_known_one_and_names_the_sync() {
    let mut task = task_behind_main(LAST_STEP);
    task.count_the_tests(12);
    task.finish_the_sync(synchronized());

    task.fail_to_count_the_tests(Some(1), false, "broken build");
    assert_eq!(task.effects(), [check_of_the_branch()]);
    pass_the_gate_of_a_ready_branch(&mut task);
    task.fail_to_count_the_tests(Some(1), false, "broken build");
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[]);

    assert_eq!(
        question_about_the_tests(&task),
        format!(
            "The number of tests is unknown: `make count` exited with code 1. \
             {SYNC_NAMED_AS_THE_CAUSE} Accept this and pass step `implement`?"
        )
    );
}

#[test]
fn number_unknown_since_the_beginning_is_not_counted_around_the_sync() {
    let mut task = task_with_counted_tests(COUNTED_TESTS, LAST_STEP);
    task.fail_to_count_the_tests(Some(1), false, "broken build");
    answer_the_only_question(&mut task, DecisionOption::CONTINUE);
    let mut task = signalled(task);

    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    assert_eq!(task.effects(), [sync_with(MAIN_COMMIT)]);
    task.finish_the_sync(synchronized());
    let last_events = end_the_last_step_with(&mut task, 5);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn fewer_tests_after_a_conflict_stop_the_step_and_name_the_sync() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);

    end_the_last_step_with(&mut task, 9);

    assert_eq!(
        question_about_the_tests(&task),
        format!(
            "The number of tests went down: 12 before, 9 now. {SYNC_NAMED_AS_THE_CAUSE} \
             Accept this and pass step `implement`?"
        )
    );
}

#[test]
fn approval_after_a_conflict_names_the_sync_too() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(APPROVED_LAST_STEP);

    end_the_last_step_with(&mut task, 9);

    assert_eq!(
        question_of_the(&task, AttentionReason::Approval),
        format!(
            "The number of tests went down: 12 before, 9 now. {SYNC_NAMED_AS_THE_CAUSE} \
             Approve step `implement`?"
        )
    );
}

#[test]
fn conflict_that_lost_no_tests_passes_without_a_question() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);

    let last_events = end_the_last_step_with(&mut task, 12);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn reject_after_a_conflict_asks_for_the_tests_that_main_did_not_remove() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);
    end_the_last_step_with(&mut task, 9);

    answer_the_only_question(&mut task, DecisionOption::REJECT);

    assert_eq!(
        task.render(&task.due_prompt()),
        format!(
            "The human did not accept the number of tests. \
             The number of tests went down: 12 before, 9 now. {SYNC_NAMED_AS_THE_CAUSE}\n\n\
             Bring the removed tests back, except those that the main branch removed itself, \
             and signal again that the step is ready."
        )
    );
}

#[test]
fn reject_after_a_counted_sync_asks_for_all_the_removed_tests() {
    let mut task = task_synchronized_with(11, 16);
    end_the_last_step_with(&mut task, 16);

    answer_the_only_question(&mut task, DecisionOption::REJECT);

    assert_eq!(
        task.render(&task.due_prompt()),
        "The human did not accept the number of tests. \
         The number of tests went down: 17 before, 16 now.\n\n\
         Bring the removed tests back and signal again that the step is ready."
    );
}

#[test]
fn rejected_number_still_names_the_sync_when_it_stays_low() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);
    end_the_last_step_with(&mut task, 9);
    answer_the_only_question(&mut task, DecisionOption::REJECT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    end_the_last_step_with(&mut task, 10);

    let question = question_about_the_tests(&task);
    assert!(question.contains("12 before, 10 now"), "{question}");
    assert!(question.contains(SYNC_NAMED_AS_THE_CAUSE), "{question}");
}

#[test]
fn accepted_number_ends_the_talk_about_the_sync() {
    let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);
    end_the_last_step_with(&mut task, 9);
    answer_the_only_question(&mut task, DecisionOption::ACCEPT);
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    synchronize_between_counts(&mut task, 9, 9);
    end_the_last_step_with(&mut task, 8);

    assert_eq!(
        question_about_the_tests(&task),
        "The number of tests went down: 9 before, 8 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn refused_sync_is_not_named_because_main_never_came_in() {
    let mut task = task_behind_main(LAST_STEP);
    for _ in 0..2 {
        task.count_the_tests(12);
        task.finish_the_sync(conflict());
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    }
    task.count_the_tests(12);
    task.finish_the_sync(conflict());
    question_of_the(&task, AttentionReason::BranchNotReady);

    answer_the_only_question(&mut task, DecisionOption::ACCEPT);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.finish_the_gate(true);
    task.count_the_tests(9);
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[]);

    assert_eq!(
        question_about_the_tests(&task),
        "The number of tests went down: 12 before, 9 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn clean_sync_with_the_same_commit_settles_the_conflict_but_a_later_commit_does_not() {
    for (main_commit, names_the_sync) in [(MAIN_COMMIT, false), (LATER_MAIN_COMMIT, true)] {
        let mut task = task_after_a_conflict_resolved_by_the_agent(LAST_STEP);
        task.finish_the_branch_check(branch_behind(main_commit));

        synchronize_between_counts(&mut task, 12, 12);
        end_the_last_step_with(&mut task, 9);

        let question = question_about_the_tests(&task);
        assert_eq!(
            question.contains(SYNC_NAMED_AS_THE_CAUSE),
            names_the_sync,
            "{main_commit}: {question}"
        );
    }
}

#[test]
fn approval_holds_when_only_main_changed_the_number() {
    let mut task = task_with_counted_tests(COUNTED_TESTS, APPROVED_LAST_STEP);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    let mut task = signalled(task);
    end_the_last_step_with(&mut task, 10);
    answer_the_only_question(&mut task, DecisionOption::APPROVE);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    synchronize_between_counts(&mut task, 10, 7);
    let last_events = end_the_last_step_with(&mut task, 7);

    assert!(is_done(&task), "{:?}", kinds(&last_events));
}

#[test]
fn stopped_count_before_the_sync_leaves_the_step_waiting_and_spends_no_attempt() {
    let mut task = task_behind_main(LAST_STEP);

    task.handle(TaskCommand::Stop);
    assert_eq!(task.effects(), []);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    assert_eq!(task.effects(), [count_is_due()]);
    synchronize_between_counts(&mut task, 12, 9);
    task.finish_the_branch_check(ready_branch());

    assert_eq!(gate_attempt_of(&task), 1);
    task.finish_the_gate(true);
    task.count_the_tests(9);
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[]);
    assert!(is_done(&task));
}

#[test]
fn stopped_count_after_the_sync_leaves_its_share_unknown() {
    let mut task = task_behind_main(LAST_STEP);
    task.count_the_tests(12);
    task.finish_the_sync(synchronized());

    task.handle(TaskCommand::Stop);
    assert_eq!(task.effects(), []);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(ready_branch());
    assert_eq!(gate_attempt_of(&task), 1);
    task.finish_the_gate(true);
    task.count_the_tests(9);
    task.finish_the_last_step_check(CHECKED_COMMIT, &[], &[]);

    let question = question_about_the_tests(&task);
    assert!(question.contains(SYNC_NAMED_AS_THE_CAUSE), "{question}");
}

#[test]
fn message_during_the_count_before_the_sync_is_read_before_the_sync() {
    let mut task = task_behind_main(LAST_STEP);
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё отписку");

    task.count_the_tests(12);

    let prompt = task.due_prompt();
    assert!(prompt.notes.contains(&HarnessNote::ReadySignalDropped));
    assert_eq!(prompt.messages.len(), 1);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    synchronize_between_counts(&mut task, 12, 12);
    task.finish_the_branch_check(ready_branch());
    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn message_does_not_lose_the_count_right_after_the_sync() {
    let mut message_during_the_sync = task_behind_main(LAST_STEP);
    message_during_the_sync.count_the_tests(12);
    message_during_the_sync.queue_message(MessageDelivery::AfterTurn, "Проверь ещё отписку");
    message_during_the_sync.finish_the_sync(synchronized());

    let mut message_during_the_count = task_behind_main(LAST_STEP);
    message_during_the_count.count_the_tests(12);
    message_during_the_count.finish_the_sync(synchronized());
    message_during_the_count.queue_message(MessageDelivery::AfterTurn, "Проверь ещё отписку");

    for mut task in [message_during_the_sync, message_during_the_count] {
        assert_eq!(task.effects(), [count_is_due()]);
        task.count_the_tests(9);

        assert_eq!(task.due_prompt().messages.len(), 1);
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        let last_events = end_the_last_step_with(&mut task, 9);
        assert!(is_done(&task), "{:?}", kinds(&last_events));
    }
}

#[test]
fn chosen_sync_put_aside_by_a_message_is_not_asked_about_again() {
    let mut task = task_with_counted_tests(COUNTED_TESTS_AND_A_QUESTION_ABOUT_THE_SYNC, LAST_STEP);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    let mut task = signalled(task);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    question_of_the(&task, AttentionReason::BranchBehind);
    answer_the_only_question(&mut task, DecisionOption::REBASE);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё отписку");
    task.count_the_tests(12);

    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(12);
    assert_eq!(task.effects(), [sync_with(MAIN_COMMIT)]);
}

#[test]
fn counts_around_the_sync_cut_off_by_a_restart_start_over() {
    let mut task = task_behind_main(LAST_STEP);
    task.print_the_number_of_tests(Some(1), false, None, "broken build");

    task.restart_the_daemon();
    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(11);
    assert_eq!(task.effects(), [sync_with(MAIN_COMMIT)]);
    task.finish_the_sync(synchronized());
    task.print_the_number_of_tests(Some(1), false, None, "broken build");
    task.restart_the_daemon();
    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(16);
    end_the_last_step_with(&mut task, 16);

    assert_eq!(
        question_about_the_tests(&task),
        "The number of tests went down: 17 before, 16 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn sync_cut_off_by_a_restart_is_counted_from_the_beginning() {
    let mut task = task_behind_main(LAST_STEP);
    task.count_the_tests(12);

    task.restart_the_daemon();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(task.effects(), [count_is_due()]);
}

#[test]
fn stop_names_the_count_and_not_the_sync() {
    let mut task = task_behind_main(LAST_STEP);

    let events = task.handle(TaskCommand::Stop);

    assert!(
        matches!(kinds(&events)[..], [EventKind::CheckCancelled { .. }]),
        "{:?}",
        kinds(&events)
    );
}
