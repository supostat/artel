mod task_in_journal;

use std::path::Path;

use artel_core::attention::{AttentionAnswer, AttentionMatter, DecisionOption, DecisionPoint};
use artel_core::task::{
    Effect, HarnessNote, ReadySignal, SkippedStep, TaskCommand, TaskCommandRefusal, TaskState,
};
use artel_core::workflow::StepPlan;
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckKind, CheckedBranch, Event, EventKind,
    MessageDelivery, Occurrence, StepLeave, StepProgress, TaskAddress, TaskOutcome,
};
use task_in_journal::{
    DemoProject, TASK_NUMBER, TASK_TITLE, TaskInJournal, kinds, owned, session_for,
};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const COMMIT_OF_THE_CHECK: &str = "b000000000000000000000000000000000000000";

const HAS_MIGRATIONS: &str = "test -d migrations";
const HAS_CHANGES: &str = "make changed";
const HAS_DOCUMENTS: &str = "test -d docs";

const CONDITION_BETWEEN_TWO_STEPS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations", "make changed"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_THE_FIRST_STEP: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]
gate = ["make migrations"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_A_DIALOG: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Обсудим миграции."
when = ["test -d migrations"]
mode = "dialog"

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_THE_LAST_STEP: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]
gate = ["make migrations"]
base_gate = false
approve = "always"
"#;

const CONDITIONS_IN_A_ROW: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]

[[step]]
id = "document"
instruction = "Опиши."
when = ["test -d docs"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_EVERY_STEP: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]

[[step]]
id = "document"
instruction = "Опиши."
when = ["test -d docs"]
"#;

const REVIEW_THAT_RETURNS_TO_A_CONDITION: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]

[[step]]
id = "document"
instruction = "Опиши."
when = ["test -d docs"]

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "migrate"
"#;

const COUNTED_TESTS: &str = r#"
[gate]
count = "make count"
"#;

const REBASE: &str = r#"sync = "rebase""#;

const ADDED_STEP: &str = "\n[[step]]\nid = \"extra\"\ninstruction = \"Ещё шаг.\"\n";

const PROTECTED_TESTS: &str = r#"
[gate]
protect = ["tests/**"]
"#;

fn check_of(step: &str, commands: &[&str]) -> Effect {
    Effect::CheckCondition {
        step: step.to_owned(),
        commands: owned(commands),
    }
}

fn check_of_the_migrations() -> Effect {
    check_of("migrate", &[HAS_MIGRATIONS])
}

fn check_of_the_documents() -> Effect {
    check_of("document", &[HAS_DOCUMENTS])
}

fn result_of(command: &str, exit_code: Option<i32>, timed_out: bool) -> TaskCommand {
    TaskCommand::RecordConditionCommand {
        command: command.to_owned(),
        exit_code,
        timed_out,
        duration_milliseconds: 15,
    }
}

fn finish_the_check(task: &mut TaskInJournal, passed: bool) -> Vec<Event> {
    task.handle(TaskCommand::RecordConditionFinished { passed })
}

fn answer_yes(task: &mut TaskInJournal) -> Vec<Event> {
    let Effect::CheckCondition { commands, .. } = task.only_effect() else {
        panic!("no condition is checked: {:?}", task.effects());
    };
    for command in &commands {
        task.handle(result_of(command, Some(0), false));
    }
    finish_the_check(task, true)
}

fn answer_no(task: &mut TaskInJournal, command: &str) -> Vec<Event> {
    end_the_check_on(task, command, Some(1), false)
}

fn give_no_answer(task: &mut TaskInJournal) -> Vec<Event> {
    end_the_check_on(task, HAS_MIGRATIONS, Some(127), false)
}

fn end_the_check_on(
    task: &mut TaskInJournal,
    command: &str,
    exit_code: Option<i32>,
    timed_out: bool,
) -> Vec<Event> {
    assert!(
        matches!(task.only_effect(), Effect::CheckCondition { .. }),
        "no condition is checked: {:?}",
        task.effects()
    );
    task.handle_with_output(
        result_of(command, exit_code, timed_out),
        "the last words of the command",
    );
    finish_the_check(task, false)
}

fn task_whose_agent_is_ready(template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_from(template);
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_at_the_condition_of_its_second_step(template: &str) -> TaskInJournal {
    let mut task = task_whose_agent_is_ready(template);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(current_step_of(&task), Some("migrate"));
    task
}

fn task_with_an_unknown_condition() -> TaskInJournal {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    give_no_answer(&mut task);
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::ConditionUnknown
    );
    task
}

fn task_at_the_condition_of_its_last_step(project_config: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        CONDITION_OF_THE_LAST_STEP,
    ));
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task
}

fn task_under_review_after_two_skipped_steps() -> TaskInJournal {
    let mut task = task_whose_agent_is_ready(REVIEW_THAT_RETURNS_TO_A_CONDITION);
    answer_no(&mut task, HAS_MIGRATIONS);
    answer_no(&mut task, HAS_DOCUMENTS);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(
        task.only_attention_item().matter.reason(),
        AttentionReason::Approval
    );
    task
}

fn branch_with(uncommitted: &[&str]) -> CheckedBranch {
    CheckedBranch {
        current_branch: Some(BRANCH.to_owned()),
        uncommitted: owned(uncommitted),
        commits: vec![BranchCommit {
            commit: "c0ffee".to_owned(),
            author: "Agent".to_owned(),
            subject: "Add the cursor".to_owned(),
            earlier: false,
        }],
        ..CheckedBranch::default()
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

fn add_a_step(task: &mut TaskInJournal) -> Vec<Event> {
    let address = TaskAddress {
        project: "demo".to_owned(),
        task: TASK_NUMBER,
    };
    let printed_plan = task
        .state()
        .step_plan()
        .text(&address, |_| StepProgress::Waiting);
    let plan = StepPlan::read(
        &(printed_plan + ADDED_STEP),
        Path::new("/plans/plan.toml"),
        task.state().steps(),
        task.settings(),
    )
    .unwrap();
    task.handle(TaskCommand::ChangeSteps(plan))
}

fn skip() -> TaskCommand {
    TaskCommand::LeaveStep(StepLeave::Skip)
}

fn return_to(step: &str) -> TaskCommand {
    TaskCommand::LeaveStep(StepLeave::Return {
        to: step.to_owned(),
        remark: None,
    })
}

fn instruction(text: &str) -> HarnessNote {
    HarnessNote::Instruction {
        task_title: TASK_TITLE.to_owned(),
        instruction: text.to_owned(),
    }
}

fn skipped_by_the_human(step: &str) -> SkippedStep {
    SkippedStep {
        step: step.to_owned(),
        unmet_condition: None,
    }
}

fn skipped_for(step: &str, command: &str) -> SkippedStep {
    SkippedStep {
        step: step.to_owned(),
        unmet_condition: Some(command.to_owned()),
    }
}

fn step_skipped_for(command: &str) -> EventKind {
    EventKind::StepSkipped {
        unmet_condition: Some(command.to_owned()),
    }
}

fn check_finished(passed: bool) -> EventKind {
    EventKind::CheckFinished {
        check: CheckKind::Condition,
        passed,
    }
}

fn check_cancelled() -> EventKind {
    EventKind::CheckCancelled {
        check: CheckKind::Condition,
    }
}

fn question_about_the_condition() -> EventKind {
    EventKind::AttentionRaised {
        reason: AttentionReason::ConditionUnknown,
    }
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

fn notes_of_the_due_turn(task: &TaskInJournal) -> Vec<HarnessNote> {
    task.due_prompt().notes
}

fn decision_point_of(task: &TaskInJournal, reason: AttentionReason) -> DecisionPoint {
    let attention_item = task.only_attention_item();
    assert_eq!(attention_item.matter.reason(), reason);
    attention_item.matter.decision_point().unwrap().clone()
}

fn answer_the_only_item(task: &mut TaskInJournal, option: &str) -> Vec<Event> {
    let attention = task.only_attention_item().number;
    task.answer(attention, option)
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
fn condition_is_checked_at_the_entry_of_the_step_before_its_first_turn() {
    let mut task = task_whose_agent_is_ready(CONDITION_BETWEEN_TWO_STEPS);

    let events = task.run_a_turn_with_the_ready_signal_of_the_agent();

    assert!(matches!(
        &kinds(&events)[..],
        [.., EventKind::StepPassed, EventKind::StepEntered]
    ));
    assert_eq!(
        task.only_effect(),
        check_of("migrate", &[HAS_MIGRATIONS, HAS_CHANGES])
    );
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn condition_of_the_first_step_is_checked_after_the_copy_the_base_gate_and_the_count() {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        COUNTED_TESTS,
        CONDITION_OF_THE_FIRST_STEP,
    ));

    let first = task.only_effect();
    task.prepare_the_copy();
    let second = task.only_effect();
    task.handle(TaskCommand::RecordBaseGateFinished { passed: true });
    let third = task.only_effect();
    task.count_the_tests(12);
    let fourth = task.only_effect();
    answer_yes(&mut task);

    assert_eq!(first, Effect::PrepareCopy);
    assert_eq!(
        second,
        Effect::RunBaseGate {
            commands: owned(&["make migrations"]),
        }
    );
    assert!(matches!(third, Effect::CountTests { .. }), "{third:?}");
    assert_eq!(fourth, check_of_the_migrations());
    assert_eq!(task.only_effect(), session_for("implement"));
}

#[test]
fn step_whose_commands_all_exit_with_zero_goes_on_as_usual() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

    let events = answer_yes(&mut task);

    assert_eq!(kinds(&events), [check_finished(true)]);
    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(
        notes_of_the_due_turn(&task),
        [instruction("Напиши миграции.")]
    );
}

#[test]
fn dialog_waits_for_the_human_only_after_its_condition_is_met() {
    let mut task = task_whose_agent_is_ready(CONDITION_OF_A_DIALOG);
    assert_eq!(task.only_effect(), check_of_the_migrations());

    answer_yes(&mut task);

    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(task.effects(), []);
    task.queue_message(MessageDelivery::AfterTurn, "Начнём.");
    assert_eq!(
        notes_of_the_due_turn(&task),
        [instruction("Обсудим миграции.")]
    );
}

#[test]
fn exit_code_one_skips_the_step_and_names_the_command_that_said_no() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

    let events = answer_no(&mut task, HAS_MIGRATIONS);

    assert_eq!(
        kinds(&events),
        [
            check_finished(false),
            step_skipped_for(HAS_MIGRATIONS),
            EventKind::StepEntered,
        ]
    );
    assert_eq!(current_step_of(&task), Some("polish"));
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn step_is_skipped_for_its_second_command_when_the_first_one_is_met() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    task.handle(result_of(HAS_MIGRATIONS, Some(0), false));

    let events = answer_no(&mut task, HAS_CHANGES);

    assert_eq!(kinds(&events)[1], step_skipped_for(HAS_CHANGES));
}

#[test]
fn command_that_gives_no_answer_never_skips_the_step_and_waits_for_the_human() {
    for (exit_code, timed_out, cause) in [
        (Some(2), false, "`test -d migrations` exited with code 2"),
        (
            Some(127),
            false,
            "`test -d migrations` exited with code 127",
        ),
        (
            None,
            false,
            "`test -d migrations` was terminated by a signal",
        ),
        (
            None,
            true,
            "`test -d migrations` was stopped because it ran longer than its time limit",
        ),
    ] {
        let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

        let events = end_the_check_on(&mut task, HAS_MIGRATIONS, exit_code, timed_out);

        assert_eq!(
            kinds(&events),
            [check_finished(false), question_about_the_condition()]
        );
        assert_eq!(current_step_of(&task), Some("migrate"));
        assert_eq!(task.effects(), []);
        let question = decision_point_of(&task, AttentionReason::ConditionUnknown).question;
        assert!(question.contains(cause), "{question}");
    }
}

#[test]
fn item_of_an_unknown_condition_says_what_happened_and_what_the_human_may_do() {
    let task = task_with_an_unknown_condition();

    let attention_item = task.only_attention_item();

    let AttentionMatter::ConditionUnknown {
        decision_point,
        output,
    } = attention_item.matter
    else {
        panic!("{:?}", attention_item.matter);
    };
    assert_eq!(attention_item.step.as_deref(), Some("migrate"));
    assert_eq!(
        decision_point.question,
        "It is unknown whether the condition of step `migrate` is met: \
         `test -d migrations` exited with code 127. \
         Run the step, check again or abandon the task? \
         To skip the step, use `artel task skip`."
    );
    let options: Vec<(&str, &str)> = decision_point
        .options
        .iter()
        .map(|option| (option.id.as_str(), option.label.as_str()))
        .collect();
    assert_eq!(
        options,
        [
            ("continue", "Run the step"),
            ("retry", "Check the condition again"),
            ("abandon", "Abandon the task"),
        ]
    );
    assert_eq!(decision_point.recommended, None);
    assert_eq!(
        decision_point.rationale.as_deref(),
        Some(
            "Exit code 0 means that the condition is met, 1 that it is not. \
             Nothing else is an answer."
        )
    );
    assert_eq!(
        task.body_text(&output.unwrap()),
        "the last words of the command"
    );
}

#[test]
fn human_runs_the_step_whose_condition_is_unknown() {
    let mut task = task_with_an_unknown_condition();

    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        notes_of_the_due_turn(&task),
        [instruction("Напиши миграции.")]
    );
}

#[test]
fn repeated_check_runs_the_whole_list_and_forgets_the_earlier_failure() {
    let mut task = task_with_an_unknown_condition();

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        task.only_effect(),
        check_of("migrate", &[HAS_MIGRATIONS, HAS_CHANGES])
    );
    answer_yes(&mut task);
    assert_eq!(
        notes_of_the_due_turn(&task),
        [instruction("Напиши миграции.")]
    );
}

#[test]
fn task_is_abandoned_at_an_unknown_condition() {
    let mut task = task_with_an_unknown_condition();

    answer_the_only_item(&mut task, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
}

#[test]
fn unknown_condition_takes_no_other_answer() {
    let mut task = task_with_an_unknown_condition();
    let attention = task.only_attention_item().number;

    let refusal = task
        .try_handle(TaskCommand::AnswerAttention {
            attention,
            answer: AttentionAnswer::option("skip"),
        })
        .unwrap_err();

    assert!(
        matches!(refusal, TaskCommandRefusal::NoSuchOption { .. }),
        "{refusal:?}"
    );
}

#[test]
fn step_with_an_unknown_condition_is_skipped_by_the_human_as_any_other() {
    let mut task = task_with_an_unknown_condition();

    let events = task.handle(skip());

    assert!(matches!(
        &kinds(&events)[..],
        [
            EventKind::StepLeaveRequested(StepLeave::Skip),
            EventKind::AttentionResolved { choice: None, .. },
            EventKind::StepSkipped {
                unmet_condition: None
            },
            EventKind::StepEntered,
        ]
    ));
    assert_eq!(current_step_of(&task), Some("polish"));
}

#[test]
fn stopped_check_leaves_the_decision_to_the_human_who_stopped_it() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&events),
        [check_cancelled(), question_about_the_condition()]
    );
    assert_eq!(task.effects(), []);
    let AttentionMatter::ConditionUnknown {
        decision_point,
        output,
    } = task.only_attention_item().matter
    else {
        panic!("{:?}", task.only_attention_item());
    };
    assert_eq!(
        decision_point.question,
        "It is unknown whether the condition of step `migrate` is met: \
         the human stopped the check. \
         Run the step, check again or abandon the task? \
         To skip the step, use `artel task skip`."
    );
    assert_eq!(decision_point.rationale, None);
    assert_eq!(output, None);
    answer_the_only_item(&mut task, DecisionOption::RETRY);
    assert_eq!(
        task.only_effect(),
        check_of("migrate", &[HAS_MIGRATIONS, HAS_CHANGES])
    );
}

#[test]
fn check_that_has_not_begun_is_not_stopped() {
    let mut task = TaskInJournal::created_from(CONDITION_OF_THE_FIRST_STEP);

    let before_the_copy = task.try_handle(TaskCommand::Stop).unwrap_err();
    task.prepare_the_copy();
    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        before_the_copy,
        TaskCommandRefusal::NothingToStop { task: TASK_NUMBER }
    );
    assert_eq!(
        kinds(&events),
        [EventKind::CheckCancelled {
            check: CheckKind::BaseGate,
        }]
    );
    assert_eq!(task.only_effect(), check_of_the_migrations());
}

#[test]
fn paused_task_begins_no_check() {
    let mut task = task_whose_agent_is_ready(CONDITION_BETWEEN_TWO_STEPS);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::Pause);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));

    task.end_turn(turn);

    let check = task.only_effect();
    assert_eq!(check, check_of("migrate", &[HAS_MIGRATIONS, HAS_CHANGES]));
    assert!(task.state().holds_back(&check));
    task.handle(TaskCommand::Resume);
    assert!(!task.state().holds_back(&check));
    assert_eq!(task.only_effect(), check);
}

#[test]
fn check_begun_before_the_pause_moves_the_paused_task() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    task.handle(TaskCommand::Pause);

    let events = answer_no(&mut task, HAS_MIGRATIONS);

    assert_eq!(
        kinds(&events),
        [
            check_finished(false),
            step_skipped_for(HAS_MIGRATIONS),
            EventKind::StepEntered,
        ]
    );
    assert_eq!(current_step_of(&task), Some("polish"));
    assert!(task.state().is_paused());
    assert!(task.state().holds_back(&task.only_effect()));
}

#[test]
fn check_cut_by_a_restart_runs_again_from_its_first_command() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    task.handle(result_of(HAS_MIGRATIONS, Some(1), false));

    let events = task.restart_the_daemon();

    assert_eq!(
        kinds(&events),
        [EventKind::DaemonStarted { keeps_ledger: true }]
    );
    assert_eq!(
        task.only_effect(),
        check_of("migrate", &[HAS_MIGRATIONS, HAS_CHANGES])
    );
    answer_yes(&mut task);
    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(task.only_effect(), session_for("implement"));
}

#[test]
fn finished_check_is_not_repeated_after_a_restart() {
    let mut with_an_answer = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    answer_yes(&mut with_an_answer);
    let mut without_an_answer = task_with_an_unknown_condition();
    let attention = without_an_answer.only_attention_item().number;

    with_an_answer.restart_the_daemon();
    without_an_answer.restart_the_daemon();

    assert_eq!(with_an_answer.only_effect(), session_for("implement"));
    assert_eq!(without_an_answer.effects(), []);
    assert_eq!(without_an_answer.only_attention_item().number, attention);
}

#[test]
fn rejected_work_goes_back_to_a_skipped_step_which_now_runs_without_a_check() {
    let mut task = task_under_review_after_two_skipped_steps();

    task.handle(TaskCommand::RejectStep);

    assert_eq!(current_step_of(&task), Some("migrate"));
    assert!(matches!(
        &notes_of_the_due_turn(&task)[..],
        [.., HarnessNote::Instruction { .. }]
    ));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(task.only_effect(), check_of_the_documents());
}

#[test]
fn step_the_human_returns_to_runs_without_a_check_and_the_next_one_is_checked_again() {
    let mut task = task_under_review_after_two_skipped_steps();

    task.handle(return_to("migrate"));

    assert_eq!(current_step_of(&task), Some("migrate"));
    assert!(matches!(
        &notes_of_the_due_turn(&task)[..],
        [
            HarnessNote::ReturnedByTheHuman { .. },
            HarnessNote::Instruction { .. }
        ]
    ));
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    assert_eq!(task.only_effect(), check_of_the_documents());
}

#[test]
fn last_step_is_skipped_after_the_checks_of_a_skip_without_its_gate_and_its_approval() {
    let mut task = task_at_the_condition_of_its_last_step(PROTECTED_TESTS);

    let events = answer_no(&mut task, HAS_MIGRATIONS);

    assert_eq!(kinds(&events), [check_finished(false)]);
    task.finish_the_branch_check(branch_with(&[]));
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert_eq!(kinds(&events)[1], step_skipped_for(HAS_MIGRATIONS));
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn human_accepts_what_the_checks_of_the_skipped_last_step_found() {
    let mut task = task_at_the_condition_of_its_last_step("");
    answer_no(&mut task, HAS_MIGRATIONS);
    task.finish_the_branch_check(branch_with(&["notes.txt"]));
    let question = decision_point_of(&task, AttentionReason::BranchNotReady).question;

    answer_the_only_item(&mut task, DecisionOption::ACCEPT);

    while matches!(task.only_effect(), Effect::CheckBranch { .. }) {
        task.finish_the_branch_check(branch_with(&["notes.txt"]));
    }
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &["notes.txt"]);
    assert_eq!(
        question,
        "Files not committed: notes.txt. Accept this and skip step `migrate`?"
    );
    assert!(kinds(&events).contains(&step_skipped_for(HAS_MIGRATIONS)));
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn rejected_finding_cancels_the_skip_and_the_last_step_runs_without_another_check() {
    let mut task = task_at_the_condition_of_its_last_step("");
    answer_no(&mut task, HAS_MIGRATIONS);
    task.finish_the_branch_check(branch_with(&["notes.txt"]));

    answer_the_only_item(&mut task, DecisionOption::REJECT);

    let notes = notes_of_the_due_turn(&task);
    assert!(
        matches!(
            &notes[..],
            [
                HarnessNote::Instruction { .. },
                HarnessNote::BranchNotReady { .. }
            ]
        ),
        "{notes:?}"
    );
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_with(&[]));
    assert!(matches!(task.only_effect(), Effect::RunGate { .. }));
}

#[test]
fn last_step_runs_when_a_message_waits_for_the_agent() {
    let mut task = task_at_the_condition_of_its_last_step("");
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");

    let events = answer_no(&mut task, HAS_MIGRATIONS);

    assert_eq!(kinds(&events), [check_finished(false)]);
    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [instruction("Напиши миграции.")]);
    assert_eq!(prompt.messages.len(), 1);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    task.finish_the_branch_check(branch_with(&[]));
    assert!(matches!(task.only_effect(), Effect::RunGate { .. }));
}

#[test]
fn message_sent_during_the_checks_of_the_skip_makes_the_last_step_run() {
    let mut task = task_at_the_condition_of_its_last_step("");
    answer_no(&mut task, HAS_MIGRATIONS);
    task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");

    task.finish_the_branch_check(branch_with(&[]));

    let prompt = task.due_prompt();
    assert_eq!(prompt.notes, [instruction("Напиши миграции.")]);
    assert_eq!(prompt.messages.len(), 1);
}

#[test]
fn last_step_kept_for_a_message_still_runs_when_the_message_is_taken_back() {
    let mut task = task_at_the_condition_of_its_last_step("");
    let message = task.queue_message(MessageDelivery::AfterTurn, "Проверь ещё журнал.");
    answer_no(&mut task, HAS_MIGRATIONS);

    task.handle(TaskCommand::RemoveMessage { message });

    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(
        notes_of_the_due_turn(&task),
        [instruction("Напиши миграции.")]
    );
}

#[test]
fn stopped_checks_of_the_skip_leave_the_last_step_standing() {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        REBASE,
        CONDITION_OF_THE_LAST_STEP,
    ));
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    answer_no(&mut task, HAS_MIGRATIONS);
    task.finish_the_branch_check(branch_behind());

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(kinds(&events), [EventKind::BranchSyncCancelled]);
    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(task.effects(), []);
}

#[test]
fn step_added_after_a_skipped_last_one_keeps_the_reason_of_the_skip() {
    let mut task = task_at_the_condition_of_its_last_step("");
    answer_no(&mut task, HAS_MIGRATIONS);
    assert!(matches!(task.only_effect(), Effect::CheckBranch { .. }));

    let events = add_a_step(&mut task);

    assert_eq!(
        kinds(&events)[1..],
        [step_skipped_for(HAS_MIGRATIONS), EventKind::StepEntered]
    );
    assert_eq!(current_step_of(&task), Some("extra"));
}

#[test]
fn task_whose_steps_are_all_skipped_is_done_without_an_agent() {
    let mut task = TaskInJournal::created_from(CONDITION_OF_EVERY_STEP);
    task.prepare_the_copy();

    let events_of_the_first_step = answer_no(&mut task, HAS_MIGRATIONS);
    let second_check = task.only_effect();
    let events = answer_no(&mut task, HAS_DOCUMENTS);

    assert_eq!(
        kinds(&events_of_the_first_step)[1..],
        [step_skipped_for(HAS_MIGRATIONS), EventKind::StepEntered]
    );
    assert_eq!(second_check, check_of_the_documents());
    assert!(closes_as_done(&events, 0), "{events:?}");
    assert_eq!(task.state().last_turn(), 0);
    assert!(
        !task
            .events()
            .iter()
            .any(|event| matches!(event.occurrence.kind, EventKind::SessionOpened { .. }))
    );
}

#[test]
fn message_sent_during_the_check_goes_with_the_first_turn_of_the_step_that_runs() {
    for (condition_is_met, step_that_runs) in [(true, "migrate"), (false, "polish")] {
        let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
        let check = task.only_effect();

        task.queue_message(MessageDelivery::AfterTurn, "Не трогай журнал.");

        assert_eq!(task.only_effect(), check);
        if condition_is_met {
            answer_yes(&mut task);
        } else {
            answer_no(&mut task, HAS_MIGRATIONS);
        }
        assert_eq!(current_step_of(&task), Some(step_that_runs));
        assert_eq!(task.due_prompt().messages.len(), 1);
    }
}

#[test]
fn message_sent_at_an_unknown_condition_waits_for_the_decision() {
    let mut task = task_with_an_unknown_condition();

    task.queue_message(MessageDelivery::AfterTurn, "Не трогай журнал.");

    assert_eq!(task.effects(), []);
    answer_the_only_item(&mut task, DecisionOption::CONTINUE);
    assert_eq!(task.due_prompt().messages.len(), 1);
}

#[test]
fn step_left_by_the_human_during_the_check_stops_it() {
    for (leave, step_after_the_leave) in [(skip(), "polish"), (return_to("implement"), "implement")]
    {
        let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

        let events = task.handle(leave);

        let kinds = kinds(&events);
        assert!(
            matches!(
                &kinds[..],
                [
                    EventKind::StepLeaveRequested(_),
                    EventKind::CheckCancelled {
                        check: CheckKind::Condition,
                    },
                    EventKind::StepSkipped {
                        unmet_condition: None,
                    } | EventKind::StepReturned { .. },
                    EventKind::StepEntered,
                ]
            ),
            "{kinds:?}"
        );
        assert_eq!(current_step_of(&task), Some(step_after_the_leave));
        assert!(matches!(task.only_effect(), Effect::StartTurn { .. }));
    }
}

#[test]
fn step_left_before_its_check_has_begun_has_no_check_to_stop() {
    let before_the_copy = TaskInJournal::created_from(CONDITION_OF_THE_FIRST_STEP);
    let mut during_the_base_gate = TaskInJournal::created_from(CONDITION_OF_THE_FIRST_STEP);
    during_the_base_gate.prepare_the_copy();

    for mut task in [before_the_copy, during_the_base_gate] {
        let events = task.handle(skip());

        assert_eq!(
            kinds(&events),
            [
                EventKind::StepLeaveRequested(StepLeave::Skip),
                EventKind::StepSkipped {
                    unmet_condition: None,
                },
                EventKind::StepEntered,
            ]
        );
    }
}

#[test]
fn last_step_left_during_its_check_goes_through_the_checks_of_a_skip() {
    let mut task = task_at_the_condition_of_its_last_step("");

    let events = task.handle(skip());

    assert_eq!(
        kinds(&events),
        [
            EventKind::StepLeaveRequested(StepLeave::Skip),
            check_cancelled(),
        ]
    );
    task.finish_the_branch_check(branch_with(&[]));
    let events = task.finish_the_last_step_check(COMMIT_OF_THE_CHECK, &[], &[]);
    assert_eq!(
        kinds(&events)[1],
        EventKind::StepSkipped {
            unmet_condition: None,
        }
    );
    assert!(closes_as_done(&events, 0), "{events:?}");
}

#[test]
fn abandoned_task_checks_nothing_more() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

    task.handle(TaskCommand::Abandon);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.effects(), [Effect::FoldCopy]);
}

#[test]
fn nobody_signals_ready_a_step_whose_condition_has_no_answer_yet() {
    let mut during_the_check =
        task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    let mut at_the_question = task_with_an_unknown_condition();

    for task in [&mut during_the_check, &mut at_the_question] {
        assert_eq!(
            task.try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman))
                .unwrap_err(),
            TaskCommandRefusal::NotAwaitingReadySignal { task: TASK_NUMBER }
        );
    }
}

#[test]
fn next_step_begins_with_the_reason_of_the_skip() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);

    answer_no(&mut task, HAS_MIGRATIONS);

    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes,
        [
            HarnessNote::StepsSkipped {
                steps: vec![skipped_for("migrate", HAS_MIGRATIONS)],
            },
            instruction("Доделай."),
        ]
    );
    assert_eq!(
        task.render(&prompt),
        "The harness skipped step `migrate`: its condition `test -d migrations` was not met.\n\
         \n\
         Task: Подписка с курсором\n\
         \n\
         Доделай."
    );
}

#[test]
fn every_step_skipped_in_a_row_is_named_with_its_own_reason() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITIONS_IN_A_ROW);
    answer_no(&mut task, HAS_MIGRATIONS);

    answer_no(&mut task, HAS_DOCUMENTS);

    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes[0],
        HarnessNote::StepsSkipped {
            steps: vec![
                skipped_for("migrate", HAS_MIGRATIONS),
                skipped_for("document", HAS_DOCUMENTS),
            ],
        }
    );
    assert!(task.render(&prompt).starts_with(
        "The harness skipped step `migrate`: its condition `test -d migrations` was not met.\n\
         \n\
         The harness skipped step `document`: its condition `test -d docs` was not met.\n\
         \n\
         Task: "
    ));
}

#[test]
fn steps_skipped_by_the_human_keep_their_words_beside_a_skip_for_a_condition() {
    let mut task = task_whose_agent_is_ready(CONDITIONS_IN_A_ROW);
    task.handle(skip());
    task.handle(skip());

    answer_no(&mut task, HAS_DOCUMENTS);

    let prompt = task.due_prompt();
    assert_eq!(
        prompt.notes[0],
        HarnessNote::StepsSkipped {
            steps: vec![
                skipped_by_the_human("implement"),
                skipped_by_the_human("migrate"),
                skipped_for("document", HAS_DOCUMENTS),
            ],
        }
    );
    assert!(task.render(&prompt).starts_with(
        "The human skipped these steps: `implement`, `migrate`. \
         Their work may be unfinished, and nothing checked it.\n\
         \n\
         The harness skipped step `document`: its condition `test -d docs` was not met.\n\
         \n\
         Task: "
    ));
}

#[test]
fn late_result_of_a_stopped_check_is_written_without_a_step_and_moves_nothing() {
    let mut task = task_at_the_condition_of_its_second_step(CONDITION_BETWEEN_TWO_STEPS);
    task.handle(TaskCommand::Stop);
    let state_at_the_question = task.state().clone();

    let mut late_events = task.handle(result_of(HAS_MIGRATIONS, Some(1), false));
    late_events.extend(finish_the_check(&mut task, false));

    assert_eq!(late_events.len(), 2);
    assert!(
        late_events
            .iter()
            .all(|event| event.occurrence.step.is_none())
    );
    assert_eq!(task.state(), &state_at_the_question);
}

#[test]
fn late_result_of_a_stopped_check_does_not_answer_the_repeated_one() {
    let mut task = task_with_an_unknown_condition();
    answer_the_only_item(&mut task, DecisionOption::RETRY);
    let state_of_the_repeated_check = task.state().clone();
    let mut state: TaskState = state_of_the_repeated_check.clone();

    for (kind, sequence_number) in [
        EventKind::CheckCommandFinished {
            check: CheckKind::Condition,
            command: HAS_MIGRATIONS.to_owned(),
            exit_code: Some(1),
            timed_out: false,
            tests: None,
        },
        check_finished(false),
        check_cancelled(),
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

    assert_eq!(state, state_of_the_repeated_check);
}
