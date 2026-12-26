mod task_in_journal;

use artel_core::attention::{AttentionMatter, DecisionPoint};
use artel_core::task::{BranchObstacle, Effect, HarnessNote, ReadySignal, TaskCommand};
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckedBranch, Event, EventKind, FinishedSync,
    MessageDelivery, StepMode, SyncMethod, SyncPolicy, TaskOutcome,
};
use task_in_journal::{DemoProject, TaskInJournal, kinds, owned, plain_interruption_of};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const MAIN_COMMIT: &str = "abc123";
const LATER_MAIN_COMMIT: &str = "def456";
const COMMIT_OF_THE_CHECK: &str = "b000000000000000000000000000000000000000";

const LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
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

const STEP_BEFORE_THE_LAST: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const DIALOG: &str = r#"
name = "feature"

[[step]]
id = "talk"
instruction = "Обсудим."
mode = "dialog"
"#;

const BRANCH_NOT_READY_RAISED: EventKind = EventKind::AttentionRaised {
    reason: AttentionReason::BranchNotReady,
};

fn with_a_copy_of_main_and_a_session(mut task: TaskInJournal) -> TaskInJournal {
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task
}

fn signalled(task: TaskInJournal) -> TaskInJournal {
    let mut task = with_a_copy_of_main_and_a_session(task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_in_the_check_of_its_branch(template: &str) -> TaskInJournal {
    signalled(TaskInJournal::created_from(template))
}

fn task_in_its_sync(template: &str) -> TaskInJournal {
    let mut task = task_in_the_check_of_its_branch(template);
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task
}

fn dialog_in_its_sync() -> TaskInJournal {
    let mut task = with_a_copy_of_main_and_a_session(TaskInJournal::created_from(DIALOG));
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    task
}

fn task_stopped_by_conflicts() -> (TaskInJournal, u64) {
    let mut task = task_in_its_sync(LAST_STEP);
    for _ in 0..2 {
        task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    }
    task.end_the_sync(conflict_in(&["src/cursor.rs"]), "CONFLICT (content)\n");
    let attention = task.only_attention_item().number;
    (task, attention)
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
        commit: "decade".to_owned(),
    }
}

fn conflict_in(files: &[&str]) -> FinishedSync {
    FinishedSync::Undone {
        conflicting_files: owned(files),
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

fn text_of_the_due_prompt(task: &TaskInJournal) -> String {
    task.render(&task.due_prompt())
}

fn is_told_about_the_failed_sync(task: &TaskInJournal) -> bool {
    task.due_prompt().notes.iter().any(|note| {
        matches!(
            note,
            HarnessNote::BranchNotReady {
                obstacle: BranchObstacle::NotSynchronized(_),
            }
        )
    })
}

fn decision_point_of(task: &TaskInJournal) -> DecisionPoint {
    let attention_item = task.only_attention_item();
    assert_eq!(
        attention_item.matter.reason(),
        AttentionReason::BranchNotReady
    );
    attention_item.matter.decision_point().unwrap().clone()
}

fn asks_for_the_approval(task: &TaskInJournal) -> bool {
    task.only_attention_item().matter.reason() == AttentionReason::Approval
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

#[test]
fn task_records_how_it_catches_up_with_the_main_branch() {
    for (project_config, policy, method) in [
        ("", SyncPolicy::Rebase, SyncMethod::Rebase),
        (
            "sync = \"rebase\"\n",
            SyncPolicy::Rebase,
            SyncMethod::Rebase,
        ),
        ("sync = \"merge\"\n", SyncPolicy::Merge, SyncMethod::Merge),
    ] {
        let mut task = signalled(TaskInJournal::created_in(
            DemoProject::with_config_and_feature_template(project_config, LAST_STEP),
        ));

        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

        let EventKind::TaskCreated { sync, .. } = &task.events()[0].occurrence.kind else {
            panic!("{:?}", task.events()[0]);
        };
        assert_eq!(*sync, Some(policy));
        assert_eq!(task.effects(), [sync_with(method, MAIN_COMMIT)]);
    }
}

#[test]
fn branch_that_fell_behind_is_synchronized_and_checked_again_before_the_gate() {
    let mut task = task_in_the_check_of_its_branch(LAST_STEP);
    let first_check = task.only_effect();
    let events_of_the_check = task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let sync = task.only_effect();
    let events_of_the_sync = task.finish_the_sync(synchronized());
    let second_check = task.only_effect();
    task.finish_the_branch_check(ready_branch());
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);
    let last_events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert_eq!(first_check, check_of_the_branch());
    assert_eq!(
        kinds(&events_of_the_check),
        [EventKind::BranchChecked(branch_behind(MAIN_COMMIT))]
    );
    assert_eq!(sync, sync_with(SyncMethod::Rebase, MAIN_COMMIT));
    assert_eq!(
        kinds(&events_of_the_sync),
        [EventKind::BranchSyncFinished(synchronized())]
    );
    assert_eq!(
        events_of_the_sync[0].occurrence.step.as_deref(),
        Some("implement")
    );
    assert_eq!(second_check, check_of_the_branch());
    assert_eq!(attempt, 1);
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn branch_that_is_not_behind_goes_to_the_gate_at_once() {
    let mut task = task_in_the_check_of_its_branch(LAST_STEP);

    task.finish_the_branch_check(ready_branch());

    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn one_signal_gives_one_sync_however_fast_the_main_branch_is() {
    let mut task = task_in_its_sync(LAST_STEP);
    task.finish_the_sync(synchronized());

    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));
    let attempt_after_one_sync = gate_attempt_of(&task);
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(attempt_after_one_sync, 1);
    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Rebase, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn branch_without_commits_is_not_synchronized() {
    let branch_without_commits = CheckedBranch {
        commits: Vec::new(),
        ..branch_behind(MAIN_COMMIT)
    };
    let mut last_step = task_in_the_check_of_its_branch(LAST_STEP);
    let mut approved_step = task_in_the_check_of_its_branch(APPROVED_STEP_BEFORE_THE_LAST);

    last_step.finish_the_branch_check(branch_without_commits.clone());
    approved_step.finish_the_branch_check(CheckedBranch {
        uncommitted: owned(&["plan.md"]),
        ..branch_without_commits
    });

    assert_eq!(gate_attempt_of(&last_step), 1);
    assert!(asks_for_the_approval(&approved_step));
}

#[test]
fn work_is_committed_before_the_branch_is_synchronized() {
    let mut task = task_in_the_check_of_its_branch(LAST_STEP);

    task.finish_the_branch_check(CheckedBranch {
        uncommitted: owned(&["src/cursor.rs"]),
        ..branch_behind(MAIN_COMMIT)
    });

    let prompt = text_of_the_due_prompt(&task);
    assert!(
        prompt.contains("These files are not committed:\n- src/cursor.rs"),
        "{prompt}"
    );
}

#[test]
fn conflict_gives_the_agent_the_files_and_the_command_and_spends_no_attempt_of_the_gate() {
    let mut task = task_in_its_sync(LAST_STEP);

    let events = task.end_the_sync(
        conflict_in(&["src/cursor.rs", "src/feed.rs"]),
        "CONFLICT (content): Merge conflict in src/cursor.rs\n",
    );
    let prompt = text_of_the_due_prompt(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let effect_after_the_turn = task.only_effect();
    task.finish_the_branch_check(ready_branch());

    assert_eq!(
        kinds(&events),
        [EventKind::BranchSyncFinished(conflict_in(&[
            "src/cursor.rs",
            "src/feed.rs"
        ]))]
    );
    assert_eq!(
        prompt,
        "Branch `task/1-podpiska-s-kursorom` is behind the main branch, and the harness could \
         not bring it up to date: `git rebase abc123` stopped on a conflict. \
         The working copy is back as it was before.\n\n\
         These files conflict:\n- src/cursor.rs\n- src/feed.rs\n\n\
         The end of its output:\n\
         CONFLICT (content): Merge conflict in src/cursor.rs\n\n\
         Run `git rebase abc123` yourself, resolve the conflicts so that both the work of the \
         task and the changes of the main branch stay, and bring it to its end.\n\n\
         After that signal again that the step is ready."
    );
    assert_eq!(effect_after_the_turn, check_of_the_branch());
    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn sync_that_fails_without_a_conflict_tells_the_agent_its_cause() {
    for (timed_out, cause) in [
        (false, "`git merge abc123` failed."),
        (
            true,
            "`git merge abc123` was stopped because it ran longer than its time limit.",
        ),
    ] {
        let mut task = signalled(TaskInJournal::created_in(
            DemoProject::with_config_and_feature_template("sync = \"merge\"\n", LAST_STEP),
        ));
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

        task.end_the_sync(
            FinishedSync::Undone {
                conflicting_files: Vec::new(),
                timed_out,
            },
            "error: gpg failed to sign the data\n",
        );

        let prompt = text_of_the_due_prompt(&task);
        assert!(prompt.contains(cause), "{prompt}");
        assert!(
            prompt.contains("error: gpg failed to sign the data"),
            "{prompt}"
        );
        assert!(
            prompt.contains("Run `git merge abc123` yourself, put right what stops it"),
            "{prompt}"
        );
        assert!(!prompt.contains("These files conflict"), "{prompt}");
    }
}

#[test]
fn interrupted_turn_repeats_what_the_agent_has_to_resolve() {
    let mut task = task_in_its_sync(LAST_STEP);
    task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
    let turn = task.start_the_due_turn();

    task.handle(plain_interruption_of(turn));
    task.open_session_for("implement", "claude");

    assert!(is_told_about_the_failed_sync(&task));
}

#[test]
fn conflicts_and_left_files_share_one_count_of_returns() {
    let mut task = task_in_its_sync(LAST_STEP);
    task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(CheckedBranch {
        current_branch: None,
        unfinished_operation: Some("rebase".to_owned()),
        ..ready_branch()
    });
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    let events = task.end_the_sync(
        conflict_in(&["src/cursor.rs", "src/feed.rs"]),
        "CONFLICT (content)\n",
    );

    assert_eq!(kinds(&events)[1..], [BRANCH_NOT_READY_RAISED]);
    assert_eq!(task.effects(), []);
    let decision_point = decision_point_of(&task);
    assert_eq!(
        decision_point.question,
        "Branch `task/1-podpiska-s-kursorom` is behind the main branch and could not be brought \
         up to date: `git rebase abc123` stopped on a conflict. \
         Files in conflict: src/cursor.rs, src/feed.rs. \
         Accept this and go on with step `implement`?"
    );
    assert_eq!(
        decision_point.rationale.as_deref(),
        Some("The agent was sent back 2 times in a row and it did not help.")
    );
}

#[test]
fn question_about_a_failed_sync_carries_the_output_of_git() {
    let (task, _) = task_stopped_by_conflicts();

    let AttentionMatter::BranchNotReady {
        output_of_the_sync: Some(output),
        ..
    } = task.only_attention_item().matter
    else {
        panic!("{:?}", task.only_attention_item());
    };

    assert_eq!(task.body_text(&output), "CONFLICT (content)\n");
}

#[test]
fn sync_that_worked_starts_the_count_of_returns_anew() {
    let mut task = task_in_its_sync(LAST_STEP);
    for _ in 0..2 {
        task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    }
    task.finish_the_sync(synchronized());
    task.finish_the_branch_check(ready_branch());
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    task.finish_the_sync(conflict_in(&["src/cursor.rs"]));

    assert!(is_told_about_the_failed_sync(&task));
}

#[test]
fn accepted_conflict_goes_on_to_the_gate_without_another_sync() {
    let (mut task, attention) = task_stopped_by_conflicts();

    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn rejected_conflict_gives_the_agent_a_turn_to_resolve_it() {
    let (mut task, attention) = task_stopped_by_conflicts();

    task.answer(attention, "reject");

    assert!(is_told_about_the_failed_sync(&task));
}

#[test]
fn conflict_in_a_dialog_asks_the_human_at_once() {
    let mut task = dialog_in_its_sync();

    let events = task.finish_the_sync(conflict_in(&["src/cursor.rs"]));

    assert_eq!(kinds(&events)[1..], [BRANCH_NOT_READY_RAISED]);
    assert_eq!(
        decision_point_of(&task).rationale.as_deref(),
        Some("The step is a dialog, so the harness does not send the agent back by itself.")
    );
}

#[test]
fn step_switched_to_a_dialog_during_the_sync_asks_the_human() {
    let mut task = task_in_its_sync(LAST_STEP);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });

    let events = task.finish_the_sync(conflict_in(&["src/cursor.rs"]));

    assert_eq!(kinds(&events)[1..], [BRANCH_NOT_READY_RAISED]);
}

#[test]
fn approved_step_shows_a_branch_that_took_the_main_one_in() {
    let mut task = task_in_the_check_of_its_branch(APPROVED_STEP_BEFORE_THE_LAST);
    let first_check = task.only_effect();
    task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    let sync = task.only_effect();
    task.finish_the_sync(synchronized());

    task.finish_the_branch_check(ready_branch());

    assert_eq!(first_check, check_of_the_branch());
    assert_eq!(sync, sync_with(SyncMethod::Rebase, MAIN_COMMIT));
    assert!(asks_for_the_approval(&task));
}

#[test]
fn approved_step_has_to_commit_its_work_only_when_a_sync_is_needed() {
    let with_a_left_file = |checked_branch: CheckedBranch| CheckedBranch {
        uncommitted: owned(&["notes.txt"]),
        ..checked_branch
    };
    let mut task_not_behind = task_in_the_check_of_its_branch(APPROVED_STEP_BEFORE_THE_LAST);
    let mut task_behind = task_in_the_check_of_its_branch(APPROVED_STEP_BEFORE_THE_LAST);

    task_not_behind.finish_the_branch_check(with_a_left_file(ready_branch()));
    task_behind.finish_the_branch_check(with_a_left_file(branch_behind(MAIN_COMMIT)));

    assert!(asks_for_the_approval(&task_not_behind));
    assert_eq!(
        text_of_the_due_prompt(&task_behind),
        "Before the human looks at the step, branch `task/1-podpiska-s-kursorom` has to be \
         brought up to date with the main branch. For this all its work has to be committed on \
         it. This is not so yet.\n\n\
         These files are not committed:\n- notes.txt\n\n\
         Commit what belongs to the task and remove what does not.\n\n\
         After that signal again that the step is ready."
    );
}

#[test]
fn approved_step_is_not_shown_in_the_middle_of_a_rebase() {
    let mut task = task_in_its_sync(APPROVED_STEP_BEFORE_THE_LAST);
    task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_branch_check(CheckedBranch {
        current_branch: None,
        unfinished_operation: Some("rebase".to_owned()),
        ..ready_branch()
    });

    let prompt = text_of_the_due_prompt(&task);
    assert!(
        prompt.contains("`git rebase` is not finished in the working copy."),
        "{prompt}"
    );
}

#[test]
fn approved_step_that_is_not_behind_is_shown_with_an_unfinished_operation_on_its_branch() {
    let mut task = task_in_the_check_of_its_branch(APPROVED_STEP_BEFORE_THE_LAST);

    task.finish_the_branch_check(CheckedBranch {
        unfinished_operation: Some("cherry-pick".to_owned()),
        ..ready_branch()
    });

    assert!(asks_for_the_approval(&task));
}

#[test]
fn step_that_nobody_approves_is_not_checked_before_the_last_one() {
    let mut task =
        with_a_copy_of_main_and_a_session(TaskInJournal::created_from(STEP_BEFORE_THE_LAST));

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(kinds(&events).contains(&EventKind::StepPassed));
}

#[test]
fn approved_step_is_not_checked_without_a_main_branch() {
    let mut task = TaskInJournal::created_from(APPROVED_STEP_BEFORE_THE_LAST);
    task.prepare_the_copy_made_from(None, BRANCH);
    task.open_session_for("implement", "claude");

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(asks_for_the_approval(&task));
}

#[test]
fn stopped_sync_leaves_the_step_waiting_for_a_new_signal() {
    let mut task = task_in_its_sync(LAST_STEP);

    let events = task.handle(TaskCommand::Stop);
    let effects_after_the_stop = task.effects();
    let late_events = task.handle(TaskCommand::RecordBranchSync(FinishedSync::Stopped));
    let effects_after_the_end = task.effects();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(kinds(&events), [EventKind::BranchSyncCancelled]);
    assert_eq!(events[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(effects_after_the_stop, []);
    assert_eq!(
        kinds(&late_events),
        [EventKind::BranchSyncFinished(FinishedSync::Stopped)]
    );
    assert_eq!(late_events[0].occurrence.step, None);
    assert_eq!(effects_after_the_end, []);
    assert_eq!(task.effects(), [check_of_the_branch()]);
}

#[test]
fn sync_that_ended_after_the_stop_moves_nothing() {
    for finished_sync in [synchronized(), conflict_in(&["src/cursor.rs"])] {
        let mut task = task_in_its_sync(LAST_STEP);
        task.handle(TaskCommand::Stop);
        let state_after_the_stop = task.state().clone();

        task.handle(TaskCommand::RecordBranchSync(finished_sync));

        assert_eq!(task.state(), &state_after_the_stop);
    }
}

#[test]
fn abandoned_task_does_not_wait_for_the_result_of_its_sync() {
    let mut task = task_in_its_sync(LAST_STEP);

    task.handle(TaskCommand::Abandon);
    let state_after_the_closing = task.state().clone();
    task.handle(TaskCommand::RecordBranchSync(FinishedSync::Stopped));

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.state(), &state_after_the_closing);
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn message_queued_during_the_sync_is_read_before_anything_else() {
    for finished_sync in [synchronized(), conflict_in(&["src/cursor.rs"])] {
        let mut task = task_in_its_sync(LAST_STEP);
        task.queue_message(MessageDelivery::Now, "Добавь пример.");
        let effect_under_the_message = task.only_effect();

        task.finish_the_sync(finished_sync);

        let prompt = task.due_prompt();
        assert_eq!(
            effect_under_the_message,
            sync_with(SyncMethod::Rebase, MAIN_COMMIT)
        );
        assert_eq!(prompt.notes, [HarnessNote::ReadySignalDropped]);
        assert_eq!(prompt.messages.len(), 1);
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        assert_eq!(task.effects(), [check_of_the_branch()]);
    }
}

#[test]
fn sync_cut_short_by_a_restart_starts_over_from_the_check() {
    let mut task = task_in_its_sync(LAST_STEP);

    task.restart_the_daemon();
    let effect_after_the_restart = task.only_effect();
    task.handle(TaskCommand::RecordBranchSync(FinishedSync::Stopped));
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(effect_after_the_restart, check_of_the_branch());
    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Rebase, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn sync_undone_without_a_stop_starts_over_from_the_check() {
    let mut task = task_in_its_sync(LAST_STEP);

    task.finish_the_sync(FinishedSync::Stopped);
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(
        task.effects(),
        [sync_with(SyncMethod::Rebase, LATER_MAIN_COMMIT)]
    );
}

#[test]
fn check_after_the_sync_stays_the_last_one_across_a_restart() {
    let mut task = task_in_its_sync(LAST_STEP);
    task.finish_the_sync(synchronized());

    task.restart_the_daemon();
    task.finish_the_branch_check(branch_behind(LATER_MAIN_COMMIT));

    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn conflicts_are_counted_and_asked_about_across_a_restart() {
    let mut task = task_in_its_sync(LAST_STEP);
    for _ in 0..2 {
        task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
        task.restart_the_daemon();
        task.open_session_for("implement", "claude");
        task.run_a_turn_with_the_ready_signal_of_the_agent();
        task.finish_the_branch_check(branch_behind(MAIN_COMMIT));
    }
    task.finish_the_sync(conflict_in(&["src/cursor.rs"]));
    let question_before = decision_point_of(&task).question;

    task.restart_the_daemon();

    assert_eq!(decision_point_of(&task).question, question_before);
}

#[test]
fn task_of_an_old_journal_is_not_synchronized() {
    let mut last_step = signalled(TaskInJournal::created_before_the_sync_was_recorded(
        LAST_STEP,
    ));
    let approved_step = signalled(TaskInJournal::created_before_the_sync_was_recorded(
        APPROVED_STEP_BEFORE_THE_LAST,
    ));

    last_step.finish_the_branch_check(branch_behind(MAIN_COMMIT));

    assert_eq!(gate_attempt_of(&last_step), 1);
    assert!(asks_for_the_approval(&approved_step));
}
