mod task_in_journal;

use artel_core::attention::{AttentionAnswer, DecisionOption};
use artel_core::task::{Effect, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal};
use artel_proto::{AttentionReason, EventKind, MessageDelivery, StepMode, TaskOutcome};
use task_in_journal::{DemoProject, TaskInJournal, kinds, plain_interruption_of};

const PROTECTED_TESTS: &str = "[gate]\nprotect = [\"tests/**\", \"Makefile\"]\n";
const BEFORE_THE_FIRST_TURN: &str = "a000000000000000000000000000000000000000";
const FIRST_CHECK: &str = "b000000000000000000000000000000000000000";
const SECOND_CHECK: &str = "c000000000000000000000000000000000000000";
const CHANGED_FILES: [&str; 2] = ["Makefile", "tests/login.rs"];

const IMPLEMENT_THEN_DESCRIBE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 1

[[step]]
id = "describe"
instruction = "Опиши."
"#;

const APPROVED_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
approve = true
"#;

const STEP_WITHOUT_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
"#;

const REJECTED_FILES: &str = "The human did not accept the changes of these protected files:\n\
                              - Makefile\n\
                              - tests/login.rs\n\n\
                              Undo these changes and signal again that the step is ready.";

fn task_before_its_first_turn(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task.save_a_checkpoint(BEFORE_THE_FIRST_TURN);
    task
}

fn task_in_the_check_of_its_first_step(template: &str) -> TaskInJournal {
    let mut task = task_before_its_first_turn(PROTECTED_TESTS, template);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    if let Effect::RunGate { .. } = task.only_effect() {
        task.finish_the_gate(true);
    }
    task
}

fn task_stopped_on_protected_files(template: &str) -> (TaskInJournal, u64) {
    let mut task = task_in_the_check_of_its_first_step(template);
    task.finish_the_step_check(FIRST_CHECK, &CHANGED_FILES);
    let attention = task.only_attention_item().number;
    (task, attention)
}

fn check_of(step: &str, comparison_point: &str) -> Effect {
    Effect::CheckStep {
        step: step.to_owned(),
        comparison_point: Some(comparison_point.to_owned()),
        protected_paths: vec!["tests/**".to_owned(), "Makefile".to_owned()],
        looks_for_uncommitted_files: false,
    }
}

fn step_checked(commit: &str, protected_files: &[&str]) -> EventKind {
    EventKind::StepChecked {
        commit: commit.to_owned(),
        protected_files: protected_files
            .iter()
            .map(|file| (*file).to_owned())
            .collect(),
        uncommitted: None,
    }
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

const GATE_PROTECTION_RAISED: EventKind = EventKind::AttentionRaised {
    reason: AttentionReason::GateProtection,
};

#[test]
fn green_gate_is_followed_by_the_check_and_a_clean_check_passes_the_step() {
    let mut task = task_before_its_first_turn(PROTECTED_TESTS, IMPLEMENT_THEN_DESCRIBE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_gate(true);
    let check_of_the_first_step = task.only_effect();
    let events = task.finish_the_step_check(FIRST_CHECK, &[]);

    assert_eq!(
        check_of_the_first_step,
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
    assert_eq!(
        kinds(&events),
        [
            step_checked(FIRST_CHECK, &[]),
            EventKind::StepPassed,
            EventKind::StepEntered,
        ]
    );
    assert_eq!(events[0].occurrence.step.as_deref(), Some("implement"));
    assert_eq!(current_step_of(&task), Some("describe"));
}

#[test]
fn step_without_a_gate_is_checked_after_the_ready_signal_against_the_end_of_the_passed_step() {
    let mut task = task_in_the_check_of_its_first_step(IMPLEMENT_THEN_DESCRIBE);
    task.finish_the_step_check(FIRST_CHECK, &[]);

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(task.only_effect(), check_of("describe", FIRST_CHECK));
}

#[test]
fn task_without_protected_paths_is_not_checked() {
    let mut task = task_before_its_first_turn("", IMPLEMENT_THEN_DESCRIBE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    let events = task.finish_the_gate(true);

    assert_eq!(
        kinds(&events),
        [
            EventKind::GateFinished { passed: true },
            EventKind::StepPassed,
            EventKind::StepEntered,
        ]
    );
    let EventKind::TaskCreated { protect, .. } = &task.events()[0].occurrence.kind else {
        panic!("{:?}", task.events()[0]);
    };
    assert!(protect.is_empty());
}

#[test]
fn red_gate_is_not_followed_by_the_check() {
    let mut task = task_before_its_first_turn(PROTECTED_TESTS, IMPLEMENT_THEN_DESCRIBE);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_gate(false);

    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::AttemptCeiling
    );
}

#[test]
fn changed_protected_files_stop_the_step_and_come_first_in_the_question() {
    let mut task = task_in_the_check_of_its_first_step(IMPLEMENT_THEN_DESCRIBE);

    let events = task.finish_the_step_check(FIRST_CHECK, &CHANGED_FILES);

    assert_eq!(
        kinds(&events),
        [
            step_checked(FIRST_CHECK, &CHANGED_FILES),
            GATE_PROTECTION_RAISED
        ]
    );
    assert_eq!(task.effects(), []);
    let attention_item = task.only_attention_item();
    let decision_point = attention_item.matter.decision_point().unwrap();
    assert_eq!(
        decision_point.question,
        "Protected files changed: Makefile, tests/login.rs. Accept this and pass step `implement`?"
    );
    let options: Vec<&str> = decision_point
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(options, ["accept", "reject", "abandon"]);
    assert_eq!(decision_point.recommended, None);
}

#[test]
fn accepted_files_pass_the_step_and_are_not_asked_about_again() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);

    let events = task.answer(attention, DecisionOption::ACCEPT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        kinds(&events),
        [
            EventKind::AttentionResolved {
                raised: attention,
                choice: Some("accept".to_owned()),
                text: None,
            },
            EventKind::StepPassed,
            EventKind::StepEntered,
        ]
    );
    assert_eq!(task.only_effect(), check_of("describe", FIRST_CHECK));
}

#[test]
fn rejected_files_start_a_turn_that_names_them_and_spend_no_attempt() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);

    task.answer(attention, DecisionOption::REJECT);

    assert_eq!(task.render(&task.due_prompt()), REJECTED_FILES);
    assert!(task.state().attention_items().is_empty());
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(
        task.only_effect(),
        Effect::RunGate {
            step: "implement".to_owned(),
            attempt: 2,
            commands: vec!["make test".to_owned()],
        }
    );
    task.finish_the_gate(true);
    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
}

#[test]
fn red_gate_after_rejected_files_still_meets_the_ceiling_of_the_step() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);
    task.answer(attention, DecisionOption::REJECT);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_gate(false);

    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::AttemptCeiling
    );
}

#[test]
fn rejected_files_start_a_turn_in_a_dialog_too() {
    let (mut task, attention) = task_stopped_on_protected_files(STEP_WITHOUT_A_GATE);
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Dialog,
    });

    task.answer(attention, DecisionOption::REJECT);

    assert_eq!(task.render(&task.due_prompt()), REJECTED_FILES);
    assert_eq!(task.state().attempt(), Some(1));
}

#[test]
fn rejected_files_are_named_again_after_an_interrupted_turn() {
    let (mut task, attention) = task_stopped_on_protected_files(STEP_WITHOUT_A_GATE);
    task.answer(attention, DecisionOption::REJECT);
    let turn = task.start_the_due_turn();

    task.handle(plain_interruption_of(turn));

    let files_in_the_next_turn = HarnessNote::ProtectedFilesRejected {
        files: CHANGED_FILES.map(str::to_owned).to_vec(),
    };
    task.open_session_for("implement", "claude");
    assert!(task.due_prompt().notes.contains(&files_in_the_next_turn));
}

#[test]
fn abandon_closes_the_task() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);

    task.answer(attention, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
}

#[test]
fn approval_shows_the_files_first_and_accepts_them() {
    let mut task = task_in_the_check_of_its_first_step(
        &IMPLEMENT_THEN_DESCRIBE.replace("max_attempts = 1", "approve = true"),
    );

    let events = task.finish_the_step_check(FIRST_CHECK, &CHANGED_FILES);
    let attention_item = task.only_attention_item();
    task.handle(TaskCommand::ApproveStep);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        kinds(&events)[1..],
        [EventKind::AttentionRaised {
            reason: AttentionReason::Approval
        }]
    );
    assert_eq!(
        attention_item.matter.decision_point().unwrap().question,
        "Protected files changed: Makefile, tests/login.rs. Approve step `implement`?"
    );
    assert_eq!(task.only_effect(), check_of("describe", FIRST_CHECK));
}

#[test]
fn approval_of_a_clean_step_asks_only_about_the_step() {
    let mut task = task_in_the_check_of_its_first_step(APPROVED_STEP);

    task.finish_the_step_check(FIRST_CHECK, &[]);

    assert_eq!(
        task.only_attention_item()
            .matter
            .decision_point()
            .unwrap()
            .question,
        "Approve step `implement`?"
    );
}

#[test]
fn rejected_step_leaves_the_comparison_point_where_it_was() {
    let mut task = task_in_the_check_of_its_first_step(APPROVED_STEP);
    task.finish_the_step_check(FIRST_CHECK, &CHANGED_FILES);

    task.handle(TaskCommand::RejectStep);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
}

#[test]
fn checkpoints_after_the_first_turn_leave_the_comparison_point_where_it_was() {
    let mut task = task_before_its_first_turn(PROTECTED_TESTS, STEP_WITHOUT_A_GATE);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);

    task.save_a_checkpoint(SECOND_CHECK);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
}

#[test]
fn checkpoint_saved_again_before_the_first_turn_leaves_the_comparison_point_where_it_was() {
    let mut task = task_before_its_first_turn(PROTECTED_TESTS, STEP_WITHOUT_A_GATE);
    task.restart_the_daemon();
    task.open_session_for("implement", "claude");

    task.save_a_checkpoint(SECOND_CHECK);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
}

#[test]
fn step_that_ends_before_any_turn_has_nothing_to_be_compared_with() {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        PROTECTED_TESTS,
        &format!("{STEP_WITHOUT_A_GATE}mode = \"dialog\"\n"),
    ));
    task.prepare_the_copy();

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(
        task.only_effect(),
        Effect::CheckStep {
            step: "implement".to_owned(),
            comparison_point: None,
            protected_paths: vec!["tests/**".to_owned(), "Makefile".to_owned()],
            looks_for_uncommitted_files: false,
        }
    );
}

#[test]
fn message_during_the_check_sets_the_green_gate_aside() {
    let mut task = task_in_the_check_of_its_first_step(IMPLEMENT_THEN_DESCRIBE);
    task.queue_message(MessageDelivery::AfterTurn, "Посмотри ещё раз");
    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );

    let events = task.finish_the_step_check(FIRST_CHECK, &CHANGED_FILES);

    assert_eq!(kinds(&events), [step_checked(FIRST_CHECK, &CHANGED_FILES)]);
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [HarnessNote::ReadySignalDropped]);
    assert_eq!(prompt.messages.len(), 1);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert!(matches!(
        task.only_effect(),
        Effect::RunGate { attempt: 2, .. }
    ));
}

#[test]
fn message_while_the_step_is_stopped_waits_for_the_reject_and_holds_the_accept_back() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);
    task.queue_message(MessageDelivery::AfterTurn, "Верни только Makefile");
    assert_eq!(task.effects(), []);

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option(DecisionOption::ACCEPT),
        })
        .unwrap_err();
    task.answer(attention, DecisionOption::REJECT);

    assert!(
        matches!(
            refusal,
            TaskCommandRefusal::MessagesNotReadYet { messages: 1, .. }
        ),
        "{refusal}"
    );
    assert_eq!(
        task.render(&task.due_prompt()),
        format!("{REJECTED_FILES}\n\nВерни только Makefile")
    );
}

#[test]
fn check_cut_off_by_a_restart_starts_over() {
    let mut task = task_in_the_check_of_its_first_step(IMPLEMENT_THEN_DESCRIBE);

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(
        task.only_effect(),
        check_of("implement", BEFORE_THE_FIRST_TURN)
    );
}

#[test]
fn stop_on_protected_files_outlives_a_restart() {
    let (mut task, attention) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);
    let item_before_the_restart = task.only_attention_item();

    task.restart_the_daemon();

    assert_eq!(task.only_attention_item(), item_before_the_restart);
    task.answer(attention, DecisionOption::ACCEPT);
    assert_eq!(current_step_of(&task), Some("describe"));
}

#[test]
fn result_of_a_check_the_task_no_longer_waits_for_is_written_without_a_step_and_moves_nothing() {
    let (mut task, _) = task_stopped_on_protected_files(IMPLEMENT_THEN_DESCRIBE);
    let state_before = task.state().clone();

    let events = task.handle(TaskCommand::RecordStepCheck {
        commit: SECOND_CHECK.to_owned(),
        protected_files: Vec::new(),
        uncommitted: None,
    });

    assert_eq!(kinds(&events), [step_checked(SECOND_CHECK, &[])]);
    assert_eq!(events[0].occurrence.step, None);
    assert_eq!(*task.state(), state_before);
}
