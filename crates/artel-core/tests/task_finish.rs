mod task_in_journal;

use artel_core::attention::{AttentionAnswer, DecisionPoint};
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_proto::{
    AttentionReason, BranchCommit, CheckedBranch, Event, EventKind, MessageDelivery, StepMode,
    TaskFinish, TaskOutcome,
};
use task_in_journal::{DemoProject, TaskInJournal, kinds, owned, plain_interruption_of};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const COMMIT_OF_THE_CHECK: &str = "b000000000000000000000000000000000000000";

const ONE_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 1
"#;

const TWO_STEPS: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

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

fn task_before_its_first_turn(template: &str) -> TaskInJournal {
    with_a_copy_and_a_session(TaskInJournal::created_from(template))
}

fn with_a_copy_and_a_session(mut task: TaskInJournal) -> TaskInJournal {
    task.prepare_the_copy_on_branch(BRANCH);
    task.open_session_for("implement", "claude");
    task
}

fn task_in_the_check_of_its_branch() -> TaskInJournal {
    let mut task = task_before_its_first_turn(ONE_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task
}

fn task_stopped_on_its_branch(left_files: &[&str]) -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_branch();
    for _ in 0..2 {
        task.finish_the_branch_check(branch_with(left_files));
        task.run_a_turn_with_the_ready_signal_of_the_agent();
    }
    task.finish_the_branch_check(branch_with(left_files));
    let attention = task.only_attention_item().number;
    (task, attention)
}

fn dialog_stopped_on_its_branch() -> (TaskInJournal, u64) {
    let mut task = task_before_its_first_turn(DIALOG);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    let attention = task.only_attention_item().number;
    (task, attention)
}

fn clean_branch() -> CheckedBranch {
    branch_with(&[])
}

fn branch_with(uncommitted: &[&str]) -> CheckedBranch {
    CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        unfinished_operation: None,
        uncommitted: owned(uncommitted),
        commits: vec![BranchCommit {
            commit: "c0ffee".to_owned(),
            author: "Agent".to_owned(),
            subject: "Add the cursor".to_owned(),
            earlier: false,
        }],
        lag: None,
    }
}

fn text_of_the_due_prompt(task: &TaskInJournal) -> String {
    task.render(&task.due_prompt())
}

fn is_sent_back(task: &TaskInJournal) -> bool {
    task.due_prompt()
        .notes
        .iter()
        .any(|note| matches!(note, HarnessNote::BranchNotReady { .. }))
}

fn decision_point_of(task: &TaskInJournal) -> DecisionPoint {
    let attention_item = task.only_attention_item();
    assert_eq!(
        attention_item.matter.reason(),
        AttentionReason::BranchNotReady
    );
    attention_item.matter.decision_point().unwrap().clone()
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

#[test]
fn task_records_how_it_finishes() {
    let task = TaskInJournal::created_from(ONE_STEP);

    let EventKind::TaskCreated { finish, .. } = &task.events()[0].occurrence.kind else {
        panic!("{:?}", task.events()[0]);
    };
    assert_eq!(*finish, Some(TaskFinish::Branch));
}

#[test]
fn branch_is_checked_between_the_ready_signal_and_the_gate_and_the_files_once_more_after_it() {
    let mut task = task_in_the_check_of_its_branch();

    let check_of_the_branch = task.only_effect();
    let events_of_the_branch_check = task.finish_the_branch_check(clean_branch());
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);
    let check_of_the_step = task.only_effect();
    let last_events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert_eq!(
        check_of_the_branch,
        Effect::CheckBranch {
            step: "implement".to_owned(),
        }
    );
    assert_eq!(
        kinds(&events_of_the_branch_check),
        [EventKind::BranchChecked(clean_branch())]
    );
    assert_eq!(
        events_of_the_branch_check[0].occurrence.step.as_deref(),
        Some("implement")
    );
    assert_eq!(attempt, 1);
    assert_eq!(
        check_of_the_step,
        Effect::CheckStep {
            step: "implement".to_owned(),
            comparison_point: None,
            protected_paths: Vec::new(),
            looks_for_uncommitted_files: true,
        }
    );
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn only_the_last_step_has_to_leave_the_branch_ready() {
    let mut task = task_before_its_first_turn(TWO_STEPS);

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(kinds(&events).contains(&EventKind::StepPassed));
    assert_eq!(
        task.only_effect(),
        Effect::CheckBranch {
            step: "implement".to_owned(),
        }
    );
}

#[test]
fn task_without_changes_is_done_without_a_question() {
    let mut task = task_before_its_first_turn(DIALOG);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    task.finish_the_branch_check(CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        ..CheckedBranch::default()
    });
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
}

#[test]
fn task_of_an_old_journal_ends_without_the_checks() {
    let mut task = with_a_copy_and_a_session(
        TaskInJournal::created_before_the_finish_was_recorded(ONE_STEP),
    );
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.finish_the_gate(true);

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
}

#[test]
fn uncommitted_files_send_the_agent_back_and_spend_no_attempt_of_the_gate() {
    let mut task = task_in_the_check_of_its_branch();

    let events = task.finish_the_branch_check(branch_with(&["src/cursor.rs", "tests/"]));
    let prompt = text_of_the_due_prompt(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(clean_branch());

    assert_eq!(
        kinds(&events),
        [EventKind::BranchChecked(branch_with(&[
            "src/cursor.rs",
            "tests/"
        ]))]
    );
    assert_eq!(
        prompt,
        "The task ends when all its work is committed on branch `task/1-podpiska-s-kursorom`. \
         This is not so yet.\n\n\
         These files are not committed:\n- src/cursor.rs\n- tests/\n\n\
         Commit what belongs to the task and remove what does not.\n\n\
         After that signal again that the step is ready."
    );
    assert_eq!(gate_attempt_of(&task), 1);
}

#[test]
fn copy_on_another_branch_or_on_none_sends_the_agent_back_to_the_branch_of_the_task() {
    for (current_branch, place_of_the_copy) in [
        (
            Some("experiment"),
            "The working copy is on branch `experiment`. ",
        ),
        (None, "The working copy is on no branch. "),
    ] {
        let mut task = task_in_the_check_of_its_branch();

        task.finish_the_branch_check(CheckedBranch {
            current_branch: current_branch.map(str::to_owned),
            ..clean_branch()
        });

        let prompt = text_of_the_due_prompt(&task);
        assert!(
            prompt.contains(&format!(
                "{place_of_the_copy}Bring the work to `{BRANCH}` and stay on it."
            )),
            "{prompt}"
        );
        assert!(!prompt.contains("not committed:"), "{prompt}");
    }
}

#[test]
fn unfinished_rebase_explains_why_the_copy_is_on_no_branch() {
    let mut task = task_in_the_check_of_its_branch();

    task.finish_the_branch_check(CheckedBranch {
        current_branch: None,
        unfinished_operation: Some("rebase".to_owned()),
        ..clean_branch()
    });

    let prompt = text_of_the_due_prompt(&task);
    assert!(
        prompt.contains("`git rebase` is not finished in the working copy. Finish it or abort it."),
        "{prompt}"
    );
    assert!(!prompt.contains("on no branch"), "{prompt}");
}

#[test]
fn interrupted_turn_repeats_what_keeps_the_branch_from_being_ready() {
    let mut task = task_in_the_check_of_its_branch();
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    let turn = task.start_the_due_turn();

    task.handle(plain_interruption_of(turn));
    task.open_session_for("implement", "claude");

    let prompt = text_of_the_due_prompt(&task);
    assert!(prompt.contains("- notes.txt"), "{prompt}");
}

#[test]
fn third_unready_branch_in_a_row_waits_for_the_human_whatever_the_causes_are() {
    let mut task = task_in_the_check_of_its_branch();
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(CheckedBranch {
        unfinished_operation: Some("merge".to_owned()),
        ..clean_branch()
    });
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let unready_for_the_third_time = CheckedBranch {
        current_branch: Some("experiment".to_owned()),
        unfinished_operation: Some("merge".to_owned()),
        ..branch_with(&["notes.txt", "src/cursor.rs"])
    };

    let events = task.finish_the_branch_check(unready_for_the_third_time.clone());

    assert_eq!(
        kinds(&events),
        [
            EventKind::BranchChecked(unready_for_the_third_time),
            BRANCH_NOT_READY_RAISED
        ]
    );
    assert_eq!(task.effects(), []);
    let decision_point = decision_point_of(&task);
    assert_eq!(
        decision_point.question,
        "`git merge` is not finished in the working copy. \
         The working copy is on branch `experiment`, not on `task/1-podpiska-s-kursorom`. \
         Files not committed: notes.txt, src/cursor.rs. \
         Accept this and go on with step `implement`?"
    );
    let options: Vec<&str> = decision_point
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(options, ["accept", "reject", "abandon"]);
    assert_eq!(decision_point.recommended, None);
    assert_eq!(
        decision_point.rationale.as_deref(),
        Some("The agent was sent back 2 times in a row and it did not help.")
    );
}

#[test]
fn ready_branch_starts_the_count_of_returns_anew() {
    let mut task =
        task_before_its_first_turn(&ONE_STEP.replace("max_attempts = 1", "max_attempts = 3"));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    for _ in 0..2 {
        task.finish_the_branch_check(branch_with(&["notes.txt"]));
        task.run_a_turn_with_the_ready_signal_of_the_agent();
    }
    task.finish_the_branch_check(clean_branch());
    task.finish_the_gate(false);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert!(is_sent_back(&task));
}

#[test]
fn accepted_branch_goes_on_to_the_gate_and_its_files_are_not_asked_about_again() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);

    let events = task.answer(attention, "accept");
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    let attempt = gate_attempt_of(&task);
    task.finish_the_gate(true);
    let last_events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["notes.txt"]);

    assert_eq!(
        kinds(&events),
        [EventKind::AttentionResolved {
            raised: attention,
            choice: Some("accept".to_owned()),
            text: None,
        }]
    );
    assert_eq!(attempt, 1);
    assert!(closes_as_done(&last_events), "{:?}", kinds(&last_events));
}

#[test]
fn file_that_was_not_accepted_sends_the_agent_back_without_the_accepted_ones() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);
    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    task.finish_the_gate(true);

    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["notes.txt", "report.txt"]);

    let prompt = text_of_the_due_prompt(&task);
    assert!(
        prompt.contains("These files are not committed:\n- report.txt\n\n"),
        "{prompt}"
    );
}

#[test]
fn rejected_branch_gives_the_agent_a_turn_and_two_more_returns() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);

    task.answer(attention, "reject");
    let prompt = text_of_the_due_prompt(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    for _ in 0..2 {
        task.finish_the_branch_check(branch_with(&["notes.txt"]));
        assert!(is_sent_back(&task));
        task.run_a_turn_with_the_ready_signal_of_the_agent();
    }
    let events = task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert!(prompt.contains("- notes.txt"), "{prompt}");
    assert!(kinds(&events).contains(&BRANCH_NOT_READY_RAISED));
}

#[test]
fn abandoned_task_with_an_unready_branch_is_closed() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);

    task.answer(attention, "abandon");

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn answer_that_the_question_does_not_offer_is_refused() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option("continue"),
        })
        .unwrap_err();

    assert!(
        matches!(refusal, TaskCommandRefusal::NoSuchOption { .. }),
        "{refusal}"
    );
}

#[test]
fn dialog_asks_the_human_at_once() {
    let (task, _) = dialog_stopped_on_its_branch();

    assert_eq!(task.effects(), []);
    assert_eq!(
        decision_point_of(&task).rationale.as_deref(),
        Some("The step is a dialog, so the harness does not send the agent back by itself.")
    );
}

#[test]
fn rejection_starts_a_turn_in_a_dialog_too() {
    let (mut task, attention) = dialog_stopped_on_its_branch();

    task.answer(attention, "reject");

    assert!(is_sent_back(&task));
}

#[test]
fn step_switched_to_a_dialog_asks_the_human_instead_of_sending_the_agent_back() {
    let mut task = task_in_the_check_of_its_branch();
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });

    let events = task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert!(kinds(&events).contains(&BRANCH_NOT_READY_RAISED));
}

#[test]
fn file_left_by_the_gate_sends_the_agent_back_and_gives_the_gate_one_more_attempt() {
    let mut task = task_in_the_check_of_its_branch();
    task.finish_the_branch_check(clean_branch());
    task.finish_the_gate(true);

    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["report.txt"]);
    let sent_back = is_sent_back(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(clean_branch());

    assert!(sent_back);
    assert_eq!(gate_attempt_of(&task), 2);
}

#[test]
fn gate_that_always_leaves_a_file_reaches_the_human_though_the_agent_cleans_up_after_it() {
    let mut task = task_in_the_check_of_its_branch();
    for _ in 0..2 {
        task.finish_the_branch_check(clean_branch());
        task.finish_the_gate(true);
        task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["report.txt"]);
        task.run_a_turn_with_the_ready_signal_of_the_agent();
    }
    task.finish_the_branch_check(clean_branch());
    task.finish_the_gate(true);

    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["report.txt"]);
    let attention = task.only_attention_item().number;
    task.answer(attention, "accept");
    let events = task.finish_the_branch_check(branch_with(&["report.txt"]));

    assert!(closes_as_done(&events), "{:?}", kinds(&events));
}

#[test]
fn file_of_the_gate_rejected_by_the_human_gives_the_gate_one_more_attempt() {
    let mut task = task_before_its_first_turn(ONE_STEP);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(clean_branch());
    task.finish_the_gate(true);
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["report.txt"]);
    let attention = task.only_attention_item().number;

    task.answer(attention, "reject");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(clean_branch());

    assert_eq!(gate_attempt_of(&task), 2);
}

#[test]
fn protected_files_are_asked_about_after_the_left_files_are_accepted() {
    let mut task = with_a_copy_and_a_session(TaskInJournal::created_in(
        DemoProject::with_config_and_feature_template("[gate]\nprotect = [\"tests/**\"]\n", DIALOG),
    ));
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    task.finish_the_branch_check(clean_branch());
    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &["tests/login.rs"], &["report.txt"]);
    let left_files = task.only_attention_item();

    task.answer(left_files.number, "accept");

    assert_eq!(left_files.matter.reason(), AttentionReason::BranchNotReady);
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::GateProtection
    );
}

#[test]
fn step_is_shown_for_approval_only_with_a_ready_branch() {
    let mut task = task_before_its_first_turn(APPROVED_STEP);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    let sent_back = is_sent_back(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(clean_branch());

    task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);

    assert!(sent_back);
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::Approval
    );
}

#[test]
fn message_queued_during_the_check_is_read_before_anything_else() {
    let mut task = task_in_the_check_of_its_branch();
    task.queue_message(MessageDelivery::AfterTurn, "Добавь пример.");

    task.finish_the_branch_check(branch_with(&["notes.txt"]));

    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [HarnessNote::ReadySignalDropped]);
    assert_eq!(prompt.messages.len(), 1);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert!(matches!(task.only_effect(), Effect::CheckBranch { .. }));
}

#[test]
fn message_waits_for_the_rejection_and_the_branch_is_not_accepted_over_it() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);
    task.queue_message(MessageDelivery::AfterTurn, "Заметки не нужны.");
    let effects_before_the_answer = task.effects();

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option("accept"),
        })
        .unwrap_err();
    task.answer(attention, "reject");

    assert_eq!(effects_before_the_answer, []);
    assert!(
        matches!(
            refusal,
            TaskCommandRefusal::MessagesNotReadYet { messages: 1, .. }
        ),
        "{refusal}"
    );
    let prompt = text_of_the_due_prompt(&task);
    assert!(prompt.contains("- notes.txt"), "{prompt}");
    assert!(prompt.contains("Заметки не нужны."), "{prompt}");
}

#[test]
fn late_result_of_the_check_is_recorded_and_moves_nothing() {
    let mut task = task_in_the_check_of_its_branch();
    task.finish_the_branch_check(clean_branch());
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::RecordBranchCheck(branch_with(&["notes.txt"])));

    assert_eq!(events.len(), 1);
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(task.state(), &state_before);
}

#[test]
fn check_of_the_branch_is_not_stopped_by_hand() {
    let mut task = task_in_the_check_of_its_branch();

    let refusal = task.try_handle(TaskCommand::Stop).unwrap_err();

    assert!(
        matches!(refusal, TaskCommandRefusal::NothingToStop { .. }),
        "{refusal}"
    );
}

#[test]
fn check_without_a_result_is_run_again_after_a_restart() {
    let mut task = task_in_the_check_of_its_branch();

    task.restart_the_daemon();

    assert!(matches!(task.only_effect(), Effect::CheckBranch { .. }));
}

#[test]
fn returns_are_counted_across_a_restart() {
    let mut task = task_in_the_check_of_its_branch();
    for _ in 0..2 {
        task.finish_the_branch_check(branch_with(&["notes.txt"]));
        task.restart_the_daemon();
        task.open_session_for("implement", "claude");
        task.run_a_turn_with_the_ready_signal_of_the_agent();
    }

    let events = task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert!(kinds(&events).contains(&BRANCH_NOT_READY_RAISED));
}

#[test]
fn question_about_the_branch_is_answered_after_a_restart() {
    let (mut task, attention) = task_stopped_on_its_branch(&["notes.txt"]);
    let question_before = decision_point_of(&task).question;

    let events = task.restart_the_daemon();
    let question_after = decision_point_of(&task).question;
    task.answer(attention, "accept");
    task.finish_the_branch_check(branch_with(&["notes.txt"]));

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(question_after, question_before);
    assert_eq!(gate_attempt_of(&task), 1);
}
