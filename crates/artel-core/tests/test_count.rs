mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption};
use artel_core::task::{
    Effect, FailedCommand, HarnessNote, ReadySignal, TaskCommand, TaskCommandRefusal,
    TestCountProblem,
};
use artel_proto::{
    AttentionReason, CheckKind, Event, EventKind, MessageDelivery, Occurrence, TaskOutcome,
};
use serde_json::json;
use task_in_journal::{
    DemoProject, TASK_NUMBER, TaskInJournal, kinds, plain_interruption_of, session_for,
};

const COUNT: &str = "[gate]\ncount = \"make count\"\n";
const COUNT_AND_PROTECTED_TESTS: &str =
    "[gate]\ncount = \"make count\"\nprotect = [\"tests/**\"]\n";
const TESTS_BEFORE_THE_WORK: u64 = 12;

const TWO_STEPS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
max_attempts = 1

[[step]]
id = "polish"
instruction = "Доработай."
gate = ["make test"]
base_gate = false
max_attempts = 1
"#;

const STEP_IN_THE_BASE_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
"#;

const STEP_WITHOUT_A_GATE_BEFORE_A_GATED_ONE: &str = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]
base_gate = false
"#;

const STEPS_WITHOUT_GATES: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
"#;

const GATE_PROTECTION_RAISED: EventKind = EventKind::AttentionRaised {
    reason: AttentionReason::GateProtection,
};

fn task_with_a_ready_copy(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.prepare_the_copy();
    task
}

fn count_is_due() -> Effect {
    Effect::CountTests {
        command: "make count".to_owned(),
    }
}

fn pass_the_gate_of_the_current_step(task: &mut TaskInJournal) {
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_gate(true);
}

fn task_counting_after_its_first_gate(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = task_with_a_ready_copy(project_config, template);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    task.open_session_for("implement", "claude");
    pass_the_gate_of_the_current_step(&mut task);
    task
}

fn task_stopped_on_fewer_tests() -> (TaskInJournal, u64) {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
    task.count_the_tests(9);
    let attention = task.only_attention_item().number;
    (task, attention)
}

fn question_of(item: &AttentionItem) -> String {
    item.matter.decision_point().unwrap().question.clone()
}

fn failed_count_of(item: AttentionItem) -> Option<FailedCommand> {
    match item.matter {
        AttentionMatter::StepApproval { failed_count, .. }
        | AttentionMatter::GateProtection { failed_count, .. }
        | AttentionMatter::BaseGateRed { failed_count, .. } => failed_count,
        matter => panic!("no count belongs to {matter:?}"),
    }
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

fn finish_the_red_base_gate(task: &mut TaskInJournal) {
    task.handle(TaskCommand::RecordBaseGateCommand {
        command: "make test".to_owned(),
        exit_code: Some(2),
        timed_out: false,
        duration_milliseconds: 1_500,
    });
    task.handle(TaskCommand::RecordBaseGateFinished { passed: false });
}

#[test]
fn command_is_fixed_at_the_creation() {
    let task = task_with_a_ready_copy(COUNT, TWO_STEPS);

    let created = serde_json::to_value(&task.events()[0]).unwrap();

    assert_eq!(created["count"], json!("make count"));
}

#[test]
fn task_without_gates_does_not_count_its_tests() {
    let mut task = task_with_a_ready_copy(COUNT, STEPS_WITHOUT_GATES);

    let created = serde_json::to_value(&task.events()[0]).unwrap();
    assert_eq!(created.get("count"), None);
    assert_eq!(task.effects(), [session_for("implement")]);

    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn tests_are_counted_before_the_first_turn_even_without_a_base_gate() {
    let mut task = task_with_a_ready_copy(COUNT, TWO_STEPS);

    assert_eq!(task.effects(), [count_is_due()]);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);

    assert_eq!(task.effects(), [session_for("implement")]);
    assert!(task.state().attention_items().is_empty());
}

#[test]
fn tests_are_counted_after_a_red_base_gate_and_the_question_comes_after_the_count() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_IN_THE_BASE_GATE);

    finish_the_red_base_gate(&mut task);
    assert_eq!(task.effects(), [count_is_due()]);
    assert!(task.state().attention_items().is_empty());
    task.count_the_tests(TESTS_BEFORE_THE_WORK);

    let item = task.only_attention_item();
    assert_eq!(item.matter.reason(), AttentionReason::BaseGateRed);
    assert_eq!(
        question_of(&item),
        "The gate is red before the work starts: `make test` exited with code 2. \
         Start the work anyway, check again or abandon the task?"
    );
    assert_eq!(failed_count_of(item), None);
}

#[test]
fn step_without_a_gate_is_passed_without_a_count() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_WITHOUT_A_GATE_BEFORE_A_GATED_ONE);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    task.open_session_for("implement", "claude");

    task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert_eq!(current_step_of(&task), Some("implement"));
}

#[test]
fn red_gate_is_not_followed_by_a_count() {
    let mut task = task_with_a_ready_copy(COUNT, TWO_STEPS);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    task.open_session_for("implement", "claude");
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    task.finish_the_gate(false);

    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::AttemptCeiling
    );
}

#[test]
fn step_with_as_many_tests_or_more_passes() {
    for tests in [TESTS_BEFORE_THE_WORK, 15] {
        let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
        assert_eq!(task.effects(), [count_is_due()]);

        let events = task.count_the_tests(tests);

        assert_eq!(
            kinds(&events),
            [
                EventKind::CheckFinished {
                    check: CheckKind::TestCount,
                    passed: true,
                },
                EventKind::StepPassed,
                EventKind::StepEntered,
            ]
        );
    }
}

#[test]
fn added_tests_raise_the_number_the_next_step_is_compared_with() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
    task.count_the_tests(15);

    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(14);

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests went down: 15 before, 14 now. Accept this and pass step `polish`?"
    );
}

#[test]
fn fewer_tests_stop_the_step_and_the_question_names_both_numbers() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);

    let events = task.count_the_tests(9);

    assert_eq!(
        kinds(&events),
        [
            EventKind::CheckFinished {
                check: CheckKind::TestCount,
                passed: true,
            },
            GATE_PROTECTION_RAISED,
        ]
    );
    assert_eq!(task.effects(), []);
    let item = task.only_attention_item();
    assert_eq!(
        question_of(&item),
        "The number of tests went down: 12 before, 9 now. Accept this and pass step `implement`?"
    );
    let options: Vec<&str> = item
        .matter
        .decision_point()
        .unwrap()
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(options, ["accept", "reject", "abandon"]);
    assert_eq!(failed_count_of(item), None);
}

#[test]
fn accepted_number_is_what_the_next_step_is_compared_with() {
    let (mut task, attention) = task_stopped_on_fewer_tests();

    task.answer(attention, DecisionOption::ACCEPT);
    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(9);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn rejected_number_starts_a_turn_that_names_it_spends_no_attempt_and_is_not_remembered() {
    let (mut task, attention) = task_stopped_on_fewer_tests();

    task.answer(attention, DecisionOption::REJECT);

    assert_eq!(
        task.render(&task.due_prompt()),
        "The human did not accept the number of tests. \
         The number of tests went down: 12 before, 9 now.\n\n\
         Bring the removed tests back and signal again that the step is ready."
    );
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
    task.count_the_tests(11);
    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests went down: 12 before, 11 now. Accept this and pass step `implement`?"
    );
}

#[test]
fn rejected_number_is_named_again_after_an_interrupted_turn() {
    let (mut task, attention) = task_stopped_on_fewer_tests();
    task.answer(attention, DecisionOption::REJECT);
    let turn = task.start_the_due_turn();

    task.handle(plain_interruption_of(turn));
    task.open_session_for("implement", "claude");

    let rejected_number = HarnessNote::TestCountRejected {
        problem: TestCountProblem::Fewer {
            before: 12,
            after: 9,
        },
    };
    assert!(task.due_prompt().notes.contains(&rejected_number));
}

#[test]
fn abandon_closes_the_task() {
    let (mut task, attention) = task_stopped_on_fewer_tests();

    task.answer(attention, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
}

#[test]
fn number_unknown_before_the_work_is_asked_about_and_shown_with_its_output() {
    for (exit_code, timed_out, failure) in [
        (Some(1), false, "`make count` exited with code 1"),
        (
            Some(0),
            false,
            "`make count` did not print one whole number",
        ),
        (
            None,
            true,
            "`make count` was stopped because it ran longer than its time limit",
        ),
    ] {
        let mut task = task_with_a_ready_copy(COUNT, TWO_STEPS);

        task.fail_to_count_the_tests(exit_code, timed_out, "broken build");

        let item = task.only_attention_item();
        assert_eq!(item.matter.reason(), AttentionReason::BaseGateRed);
        assert_eq!(
            question_of(&item),
            format!(
                "The number of tests is unknown: {failure}. \
                 Start the work anyway, check again or abandon the task?"
            )
        );
        assert_eq!(task.effects(), []);
        let output = failed_count_of(item).unwrap().output.unwrap();
        assert_eq!(task.body_text(&output), "broken build");
    }
}

#[test]
fn red_base_gate_and_unknown_number_share_one_question() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_IN_THE_BASE_GATE);

    finish_the_red_base_gate(&mut task);
    task.fail_to_count_the_tests(Some(1), false, "broken build");

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The gate is red before the work starts: `make test` exited with code 2. \
         The number of tests is unknown: `make count` exited with code 1. \
         Start the work anyway, check again or abandon the task?"
    );
}

#[test]
fn retry_before_the_work_runs_the_base_gate_and_the_count_again() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_IN_THE_BASE_GATE);
    finish_the_red_base_gate(&mut task);
    task.fail_to_count_the_tests(Some(1), false, "broken build");
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::RETRY);
    assert_eq!(
        task.effects(),
        [Effect::RunBaseGate {
            commands: vec!["make test".to_owned()]
        }]
    );
    task.handle(TaskCommand::RecordBaseGateFinished { passed: true });
    task.count_the_tests(TESTS_BEFORE_THE_WORK);

    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn first_known_number_is_what_later_steps_are_compared_with() {
    let mut task = task_with_a_ready_copy(COUNT, TWO_STEPS);
    task.fail_to_count_the_tests(Some(1), false, "broken build");
    let attention = task.only_attention_item().number;
    task.answer(attention, DecisionOption::CONTINUE);
    task.open_session_for("implement", "claude");

    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(5);
    assert_eq!(current_step_of(&task), Some("polish"));
    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(4);

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests went down: 5 before, 4 now. Accept this and pass step `polish`?"
    );
}

#[test]
fn unknown_number_is_not_taken_for_zero() {
    let mut task = task_with_a_ready_copy(COUNT, TWO_STEPS);
    task.count_the_tests(0);
    task.open_session_for("implement", "claude");
    pass_the_gate_of_the_current_step(&mut task);

    task.fail_to_count_the_tests(Some(1), false, "0");

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests is unknown: `make count` exited with code 1. \
         Accept this and pass step `implement`?"
    );
}

#[test]
fn unknown_number_after_the_gate_stops_the_step_and_accept_keeps_the_last_known_one() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);

    task.fail_to_count_the_tests(Some(1), false, "broken build");
    let item = task.only_attention_item();
    let attention = item.number;
    assert_eq!(item.matter.reason(), AttentionReason::GateProtection);
    let output = failed_count_of(item).unwrap().output.unwrap();
    assert_eq!(task.body_text(&output), "broken build");

    task.answer(attention, DecisionOption::ACCEPT);
    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(11);

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests went down: 12 before, 11 now. Accept this and pass step `polish`?"
    );
}

#[test]
fn rejected_unknown_number_goes_to_the_agent_with_the_output_of_the_command() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
    task.fail_to_count_the_tests(Some(1), false, "broken build");
    let attention = task.only_attention_item().number;

    task.answer(attention, DecisionOption::REJECT);

    assert_eq!(
        task.render(&task.due_prompt()),
        "The human did not accept the number of tests. \
         The number of tests is unknown: `make count` exited with code 1.\n\n\
         The end of its output:\nbroken build\n\n\
         Make the tests countable again and signal again that the step is ready."
    );
}

#[test]
fn changed_files_and_fewer_tests_share_one_stop_and_one_turn() {
    let mut task = task_counting_after_its_first_gate(COUNT_AND_PROTECTED_TESTS, TWO_STEPS);

    task.count_the_tests(9);
    task.finish_the_step_check("b0", &["tests/login.rs"]);
    let item = task.only_attention_item();
    task.answer(item.number, DecisionOption::REJECT);

    assert_eq!(
        question_of(&item),
        "Protected files changed: tests/login.rs. \
         The number of tests went down: 12 before, 9 now. \
         Accept this and pass step `implement`?"
    );
    assert_eq!(
        task.due_prompt().notes,
        [
            HarnessNote::ProtectedFilesRejected {
                files: vec!["tests/login.rs".to_owned()],
            },
            HarnessNote::TestCountRejected {
                problem: TestCountProblem::Fewer {
                    before: 12,
                    after: 9,
                },
            },
        ]
    );
}

#[test]
fn fewer_tests_stop_a_step_whose_protected_files_are_untouched() {
    let mut task = task_counting_after_its_first_gate(COUNT_AND_PROTECTED_TESTS, TWO_STEPS);

    task.count_the_tests(9);
    task.finish_the_step_check("b0", &[]);
    let attention = task.only_attention_item().number;
    task.answer(attention, DecisionOption::REJECT);

    assert_eq!(
        task.due_prompt().notes,
        [HarnessNote::TestCountRejected {
            problem: TestCountProblem::Fewer {
                before: 12,
                after: 9,
            },
        }]
    );
}

#[test]
fn approval_names_the_numbers_first_and_accepts_them() {
    let approved_step = TWO_STEPS.replacen("max_attempts = 1", "approve = true", 1);
    let mut task = task_counting_after_its_first_gate(COUNT, &approved_step);

    task.count_the_tests(9);
    let item = task.only_attention_item();
    task.handle(TaskCommand::ApproveStep);
    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(9);

    assert_eq!(item.matter.reason(), AttentionReason::Approval);
    assert_eq!(
        question_of(&item),
        "The number of tests went down: 12 before, 9 now. Approve step `implement`?"
    );
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn rejected_step_leaves_the_last_known_number_where_it_was() {
    let approved_step = TWO_STEPS.replacen("max_attempts = 1", "approve = true", 1);
    let mut task = task_counting_after_its_first_gate(COUNT, &approved_step);
    task.count_the_tests(9);

    task.handle(TaskCommand::RejectStep);
    pass_the_gate_of_the_current_step(&mut task);
    task.count_the_tests(9);

    assert_eq!(
        question_of(&task.only_attention_item()),
        "The number of tests went down: 12 before, 9 now. Approve step `implement`?"
    );
}

#[test]
fn message_during_the_count_sets_the_green_gate_aside() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё отписку");

    task.count_the_tests(9);

    assert!(task.state().attention_items().is_empty());
    let prompt = task.due_prompt();
    assert!(prompt.notes.contains(&HarnessNote::ReadySignalDropped));
    assert_eq!(prompt.messages.len(), 1);
    pass_the_gate_of_the_current_step(&mut task);
    assert_eq!(task.effects(), [count_is_due()]);
}

#[test]
fn message_at_the_stop_holds_the_accept_back() {
    let (mut task, attention) = task_stopped_on_fewer_tests();
    task.queue_message(MessageDelivery::AfterTurn, "Верни тесты");

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option(DecisionOption::ACCEPT),
        })
        .unwrap_err();

    assert!(
        matches!(refusal, TaskCommandRefusal::MessagesNotReadYet { .. }),
        "{refusal}"
    );
}

#[test]
fn count_cut_off_by_a_restart_starts_over() {
    let mut before_the_work = task_with_a_ready_copy(COUNT, TWO_STEPS);
    let mut after_the_gate = task_counting_after_its_first_gate(COUNT, TWO_STEPS);
    for task in [&mut before_the_work, &mut after_the_gate] {
        task.print_the_number_of_tests(Some(1), false, None, "broken build");

        task.restart_the_daemon();

        assert_eq!(task.effects(), [count_is_due()]);
        task.handle(TaskCommand::RecordTestCountFinished { passed: false });
        assert_eq!(task.effects(), [count_is_due()]);
        task.count_the_tests(TESTS_BEFORE_THE_WORK);
        assert!(task.state().attention_items().is_empty());
    }
    assert_eq!(before_the_work.effects(), [session_for("implement")]);
    assert_eq!(current_step_of(&after_the_gate), Some("polish"));
}

#[test]
fn stop_on_fewer_tests_outlives_a_restart() {
    let (mut task, _) = task_stopped_on_fewer_tests();
    let item_before_the_restart = task.only_attention_item();

    task.restart_the_daemon();

    assert_eq!(task.only_attention_item(), item_before_the_restart);
    assert_eq!(task.effects(), []);
}

#[test]
fn stop_before_the_work_skips_the_count_and_keeps_the_red_base_gate() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_IN_THE_BASE_GATE);
    finish_the_red_base_gate(&mut task);

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&events),
        [
            EventKind::CheckCancelled {
                check: CheckKind::TestCount,
            },
            EventKind::AttentionRaised {
                reason: AttentionReason::BaseGateRed,
            },
        ]
    );
    let attention = task.only_attention_item().number;
    task.answer(attention, DecisionOption::CONTINUE);
    assert_eq!(task.effects(), [session_for("implement")]);
}

#[test]
fn stopped_base_gate_is_still_followed_by_the_count() {
    let mut task = task_with_a_ready_copy(COUNT, STEP_IN_THE_BASE_GATE);

    task.handle(TaskCommand::Stop);

    assert_eq!(task.effects(), [count_is_due()]);
}

#[test]
fn stop_after_the_gate_leaves_the_step_standing_and_a_new_signal_runs_the_gate_again() {
    let mut task = task_counting_after_its_first_gate(COUNT, TWO_STEPS);

    task.handle(TaskCommand::Stop);
    assert_eq!(task.effects(), []);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert_eq!(
        task.only_effect(),
        Effect::RunGate {
            step: "implement".to_owned(),
            attempt: 2,
            commands: vec!["make test".to_owned()],
        }
    );
    task.finish_the_gate(true);
    task.count_the_tests(TESTS_BEFORE_THE_WORK);
    assert_eq!(current_step_of(&task), Some("polish"));
}

#[test]
fn late_result_of_a_count_moves_nothing() {
    for task in [
        task_with_a_ready_copy(COUNT, TWO_STEPS),
        task_counting_after_its_first_gate(COUNT, TWO_STEPS),
    ] {
        let mut state = task.state().clone();

        for (kind, sequence_number) in [
            EventKind::CheckCommandFinished {
                check: CheckKind::TestCount,
                command: "make count".to_owned(),
                exit_code: Some(0),
                timed_out: false,
                tests: Some(1),
            },
            EventKind::CheckFinished {
                check: CheckKind::TestCount,
                passed: true,
            },
            EventKind::CheckCancelled {
                check: CheckKind::TestCount,
            },
        ]
        .into_iter()
        .zip(100..)
        {
            let written_without_a_step = Occurrence {
                task: Some(TASK_NUMBER),
                ..Occurrence::new(task.now(), kind)
            };
            state.apply(&Event::new(
                sequence_number,
                "demo",
                written_without_a_step,
                None,
            ));
        }

        assert_eq!(&state, task.state());
    }
}
