mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionMatter, DecisionOption};
use artel_core::task::{
    Effect, ReadySignal, SavedStackState, TaskCommand, TaskCommandRefusal, TaskState,
};
use artel_proto::{
    AttentionReason, BranchCommit, BranchLag, CheckKind, CheckedBranch, Event, EventKind,
    MessageDelivery, Occurrence, ReasonToLeaveTheStack, RestorePoint, StackMoment, StepLeave,
    TaskOutcome,
};
use task_in_journal::{DemoProject, TASK_NUMBER, TaskInJournal, kinds, owned, session_for};

const BRANCH: &str = "task/1-podpiska-s-kursorom";
const MAIN_BRANCH: &str = "refs/heads/main";
const DUMP: &str = "make dump";
const DUMP_THE_QUEUE: &str = "make dump-queue";
const HAS_MIGRATIONS: &str = "test -d migrations";

const STACK_WITH_A_STATE: &str = r#"
[worktree]
snapshot = ["make dump", "make dump-queue"]
restore = ["make load"]
"#;

const STACK_WITH_A_STATE_AND_COUNTED_TESTS: &str = r#"
[worktree]
snapshot = ["make dump", "make dump-queue"]
restore = ["make load"]

[gate]
count = "make count"
"#;

const TWO_STEPS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const TWO_STEPS_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
gate = ["make test"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const FIRST_STEP_WITH_A_GATE: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
when = ["test -d migrations"]
gate = ["make test"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_THE_SECOND_STEP: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const CONDITION_OF_THE_ONLY_STEP: &str = r#"
name = "feature"

[[step]]
id = "migrate"
instruction = "Напиши миграции."
when = ["test -d migrations"]
"#;

const DIALOG: &str = r#"
name = "feature"

[[step]]
id = "discuss"
instruction = "Обсудим."
mode = "dialog"

[[step]]
id = "polish"
instruction = "Доделай."
"#;

const REVIEW_THAT_RETURNS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."

[[step]]
id = "review"
instruction = "Покажи результат."
approve = "always"
on_fail = "implement"
"#;

fn task_created_with(project_config: &str, template: &str) -> TaskInJournal {
    TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ))
}

fn task_with_a_ready_copy(template: &str) -> TaskInJournal {
    let mut task = task_created_with(STACK_WITH_A_STATE, template);
    task.prepare_the_copy();
    task
}

fn task_whose_agent_is_ready(template: &str) -> TaskInJournal {
    let mut task = task_with_a_ready_copy(template);
    task.open_session_for("implement", "claude");
    task
}

fn task_at_the_condition_of_its_only_step() -> TaskInJournal {
    let mut task = task_created_with(STACK_WITH_A_STATE, CONDITION_OF_THE_ONLY_STEP);
    task.prepare_the_copy_made_from(Some(MAIN_BRANCH), BRANCH);
    task.open_session_for("implement", "claude");
    task
}

fn task_with_a_failed_snapshot() -> TaskInJournal {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    fail_the_snapshot_on(&mut task, DUMP, Some(2), false);
    task
}

fn number_of_the_last_entry(task: &TaskInJournal) -> u64 {
    task.events()
        .iter()
        .rfind(|event| event.occurrence.kind == EventKind::StepEntered)
        .unwrap()
        .sequence_number
}

fn save_at_the_last_entry(task: &TaskInJournal) -> Effect {
    Effect::SaveStackState {
        number: number_of_the_last_entry(task),
    }
}

fn result_of(command: &str, exit_code: Option<i32>, timed_out: bool) -> TaskCommand {
    TaskCommand::RecordStackSnapshotCommand {
        command: command.to_owned(),
        exit_code,
        timed_out,
        duration_milliseconds: 15,
    }
}

fn finish_the_snapshot(task: &mut TaskInJournal, passed: bool) -> Vec<Event> {
    task.handle(TaskCommand::RecordStackSnapshotFinished { passed })
}

fn save_the_stack(task: &mut TaskInJournal) -> Vec<Event> {
    assert_eq!(task.only_effect(), save_at_the_last_entry(task));
    for command in [DUMP, DUMP_THE_QUEUE] {
        task.handle(result_of(command, Some(0), false));
    }
    finish_the_snapshot(task, true)
}

fn fail_the_snapshot_on(
    task: &mut TaskInJournal,
    command: &str,
    exit_code: Option<i32>,
    timed_out: bool,
) -> Vec<Event> {
    assert_eq!(task.only_effect(), save_at_the_last_entry(task));
    task.handle_with_output(
        result_of(command, exit_code, timed_out),
        "connection refused",
    );
    finish_the_snapshot(task, false)
}

fn end_the_condition_with(task: &mut TaskInJournal, exit_code: i32) -> Vec<Event> {
    task.handle(TaskCommand::RecordConditionCommand {
        command: HAS_MIGRATIONS.to_owned(),
        exit_code: Some(exit_code),
        timed_out: false,
        duration_milliseconds: 15,
    });
    task.handle(TaskCommand::RecordConditionFinished {
        passed: exit_code == 0,
    })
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

fn answer_the_only_item(task: &mut TaskInJournal, option: &str) -> Vec<Event> {
    let attention = task.only_attention_item().number;
    task.answer(attention, option)
}

fn question_of_the_only_item(task: &TaskInJournal) -> String {
    let item = task.only_attention_item();
    assert_eq!(item.matter.reason(), AttentionReason::StackSnapshotFailed);
    item.matter.decision_point().unwrap().question.clone()
}

fn output_of_the_only_item(task: &TaskInJournal) -> Option<String> {
    let AttentionMatter::StackSnapshotFailed { output, .. } = task.only_attention_item().matter
    else {
        panic!("{:?}", task.only_attention_item());
    };
    output.map(|output| task.body_text(&output))
}

fn snapshot_finished(passed: bool) -> EventKind {
    EventKind::CheckFinished {
        check: CheckKind::StackSnapshot,
        passed,
    }
}

fn snapshot_cancelled() -> EventKind {
    EventKind::CheckCancelled {
        check: CheckKind::StackSnapshot,
    }
}

fn question_about_the_snapshot() -> EventKind {
    EventKind::AttentionRaised {
        reason: AttentionReason::StackSnapshotFailed,
    }
}

fn current_step_of(task: &TaskInJournal) -> Option<&str> {
    task.state().current_step().map(|step| step.id.as_str())
}

fn starts_a_turn(task: &TaskInJournal) -> bool {
    matches!(task.effects()[..], [Effect::StartTurn { .. }])
}

fn branch_with_a_commit() -> CheckedBranch {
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

fn mark_of_the_stack_in_the_creation_of(task: &TaskInJournal) -> bool {
    match task.events()[0].occurrence.kind {
        EventKind::TaskCreated { stack_state, .. } => stack_state,
        ref other => panic!("{other:?}"),
    }
}

#[test]
fn task_remembers_from_its_creation_whether_its_stack_has_a_state() {
    let with_the_keys = task_created_with(STACK_WITH_A_STATE, TWO_STEPS);
    let mut without_the_keys = task_created_with("", TWO_STEPS);
    without_the_keys.prepare_the_copy();

    assert!(mark_of_the_stack_in_the_creation_of(&with_the_keys));
    assert!(!mark_of_the_stack_in_the_creation_of(&without_the_keys));
    assert_eq!(without_the_keys.only_effect(), session_for("implement"));
}

#[test]
fn task_created_before_the_mark_existed_saves_nothing() {
    let events: Vec<Event> = task_with_a_ready_copy(TWO_STEPS)
        .events()
        .into_iter()
        .map(|mut event| {
            if let EventKind::TaskCreated { stack_state, .. } = &mut event.occurrence.kind {
                *stack_state = false;
            }
            event
        })
        .collect();

    let state = TaskState::fold(TASK_NUMBER, &events).unwrap();

    assert_eq!(state.pending_effects(), [session_for("implement")]);
}

#[test]
fn stack_of_the_first_step_is_saved_after_the_copy_the_base_gate_the_count_and_the_condition() {
    let mut task = task_created_with(STACK_WITH_A_STATE_AND_COUNTED_TESTS, FIRST_STEP_WITH_A_GATE);

    let first = task.only_effect();
    task.prepare_the_copy();
    let second = task.only_effect();
    task.handle(TaskCommand::RecordBaseGateFinished { passed: true });
    let third = task.only_effect();
    task.count_the_tests(12);
    let fourth = task.only_effect();
    end_the_condition_with(&mut task, 0);
    let fifth = task.only_effect();
    let events = save_the_stack(&mut task);

    assert_eq!(first, Effect::PrepareCopy);
    assert!(matches!(second, Effect::RunBaseGate { .. }), "{second:?}");
    assert!(matches!(third, Effect::CountTests { .. }), "{third:?}");
    assert!(
        matches!(fourth, Effect::CheckCondition { .. }),
        "{fourth:?}"
    );
    assert_eq!(fifth, save_at_the_last_entry(&task));
    assert_eq!(kinds(&events), [snapshot_finished(true)]);
    assert_eq!(task.only_effect(), session_for("implement"));
}

#[test]
fn stack_is_saved_at_every_entry_once_under_a_number_of_its_own() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    let first = number_of_the_last_entry(&task);
    save_the_stack(&mut task);
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
    assert!(
        !task
            .effects()
            .contains(&Effect::SaveStackState { number: first })
    );

    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    let second = number_of_the_last_entry(&task);

    assert_eq!(current_step_of(&task), Some("polish"));
    assert_ne!(first, second);
    assert_eq!(
        task.only_effect(),
        Effect::SaveStackState { number: second }
    );
    save_the_stack(&mut task);
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn step_skipped_for_its_condition_saves_nothing() {
    let mut task = task_whose_agent_is_ready(CONDITION_OF_THE_SECOND_STEP);
    save_the_stack(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    end_the_condition_with(&mut task, 1);

    assert_eq!(current_step_of(&task), Some("polish"));
    assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
    let saves_of_the_skipped_step = task
        .events()
        .iter()
        .filter(|event| event.occurrence.step.as_deref() == Some("migrate"))
        .filter(|event| event.occurrence.kind == snapshot_finished(true))
        .count();
    assert_eq!(saves_of_the_skipped_step, 0);
}

#[test]
fn step_that_runs_without_the_answer_of_its_condition_still_saves_the_stack() {
    let mut task = task_whose_agent_is_ready(CONDITION_OF_THE_SECOND_STEP);
    save_the_stack(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    end_the_condition_with(&mut task, 127);

    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    assert_eq!(current_step_of(&task), Some("migrate"));
    assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
}

#[test]
fn step_the_work_returns_to_saves_the_stack_anew() {
    let mut task = task_whose_agent_is_ready(REVIEW_THAT_RETURNS);
    save_the_stack(&mut task);
    let first = number_of_the_last_entry(&task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    save_the_stack(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();

    answer_the_only_item(&mut task, DecisionOption::REJECT);
    let after_the_rejection = number_of_the_last_entry(&task);
    save_the_stack(&mut task);
    task.handle(return_to("implement"));
    let after_the_word_of_the_human = number_of_the_last_entry(&task);

    assert_eq!(current_step_of(&task), Some("implement"));
    assert_ne!(first, after_the_rejection);
    assert_ne!(after_the_rejection, after_the_word_of_the_human);
    assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
}

#[test]
fn dialog_saves_the_stack_before_anybody_speaks() {
    let mut task = task_whose_agent_is_ready(DIALOG);

    save_the_stack(&mut task);

    assert_eq!(task.effects(), []);
    task.queue_message(MessageDelivery::AfterTurn, "Начнём.");
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn message_sent_during_the_snapshot_goes_with_the_first_turn() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);

    task.queue_message(MessageDelivery::Now, "Начни с журнала.");
    let during_the_snapshot = task.only_effect();
    save_the_stack(&mut task);

    assert_eq!(during_the_snapshot, save_at_the_last_entry(&task));
    assert_eq!(task.due_prompt().messages.len(), 1);
}

#[test]
fn last_step_kept_for_a_message_saves_the_stack_before_its_first_turn() {
    let mut task = task_at_the_condition_of_its_only_step();
    task.queue_message(MessageDelivery::AfterTurn, "Миграции всё же нужны.");

    end_the_condition_with(&mut task, 1);

    assert_eq!(current_step_of(&task), Some("migrate"));
    save_the_stack(&mut task);
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn last_step_whose_skip_the_human_rejected_saves_the_stack_before_its_first_turn() {
    let mut task = task_at_the_condition_of_its_only_step();
    end_the_condition_with(&mut task, 1);
    task.finish_the_branch_check(CheckedBranch {
        uncommitted: owned(&["notes.md"]),
        ..branch_with_a_commit()
    });

    answer_the_only_item(&mut task, DecisionOption::REJECT);

    save_the_stack(&mut task);
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn last_step_that_waited_for_the_human_waits_after_the_snapshot_too() {
    let mut task = task_at_the_condition_of_its_only_step();
    end_the_condition_with(&mut task, 1);
    task.finish_the_branch_check(CheckedBranch {
        lag: Some(BranchLag {
            main_commit: "abc123".to_owned(),
            commits_behind: 2,
        }),
        ..branch_with_a_commit()
    });

    task.handle(TaskCommand::Stop);

    save_the_stack(&mut task);
    assert_eq!(task.effects(), []);
    assert_eq!(current_step_of(&task), Some("migrate"));
}

#[test]
fn failed_snapshot_stops_the_step_and_tells_the_human_why() {
    for (exit_code, timed_out, cause) in [
        (Some(2), false, "`make dump-queue` exited with code 2"),
        (None, false, "`make dump-queue` was terminated by a signal"),
        (
            None,
            true,
            "`make dump-queue` was stopped because it ran longer than its time limit",
        ),
    ] {
        let mut task = task_whose_agent_is_ready(TWO_STEPS);
        task.handle(result_of(DUMP, Some(0), false));

        let events = fail_the_snapshot_on(&mut task, DUMP_THE_QUEUE, exit_code, timed_out);

        assert_eq!(
            kinds(&events),
            [snapshot_finished(false), question_about_the_snapshot()]
        );
        assert_eq!(task.effects(), []);
        assert_eq!(
            question_of_the_only_item(&task),
            format!(
                "The state of the stack was not saved at the start of step `implement`: {cause}. \
                 Save it again, run the step without it or abandon the task?"
            )
        );
        assert_eq!(
            output_of_the_only_item(&task).as_deref(),
            Some("connection refused")
        );
    }
}

#[test]
fn snapshot_stopped_by_the_human_leaves_the_decision_to_the_human() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&events),
        [snapshot_cancelled(), question_about_the_snapshot()]
    );
    assert_eq!(task.effects(), []);
    let question = question_of_the_only_item(&task);
    assert!(
        question.contains("the human stopped the commands"),
        "{question}"
    );
    assert_eq!(output_of_the_only_item(&task), None);
}

#[test]
fn keys_taken_out_of_the_settings_fail_the_snapshot_until_they_are_back() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);

    let events = finish_the_snapshot(&mut task, false);
    let question = question_of_the_only_item(&task);
    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(
        kinds(&events),
        [snapshot_finished(false), question_about_the_snapshot()]
    );
    assert!(
        question.contains("the settings of the project no longer name the commands"),
        "{question}"
    );
    save_the_stack(&mut task);
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn repeated_snapshot_runs_the_whole_list_under_the_same_number_and_forgets_the_failure() {
    let mut task = task_with_a_failed_snapshot();
    let number = number_of_the_last_entry(&task);

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(task.only_effect(), Effect::SaveStackState { number });
    assert_eq!(task.state().attention_items(), []);
    save_the_stack(&mut task);
    assert!(starts_a_turn(&task), "{:?}", task.effects());
}

#[test]
fn step_goes_on_without_a_saved_stack_when_the_human_says_so() {
    let mut task = task_with_a_failed_snapshot();

    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    assert!(starts_a_turn(&task), "{:?}", task.effects());
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn task_is_abandoned_at_a_failed_snapshot() {
    let mut task = task_with_a_failed_snapshot();

    answer_the_only_item(&mut task, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.only_effect(), Effect::FoldCopy);
}

#[test]
fn step_with_a_failed_snapshot_is_left_by_the_human_as_any_other() {
    for (leave, step_after_it) in [(skip(), "polish"), (return_to("implement"), "implement")] {
        let mut task = task_with_a_failed_snapshot();

        task.handle(leave);

        assert_eq!(current_step_of(&task), Some(step_after_it));
        assert_eq!(task.state().attention_items(), []);
        assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
    }
}

#[test]
fn failed_snapshot_takes_no_other_answer_and_no_ready_signal() {
    let mut task = task_with_a_failed_snapshot();
    let attention = task.only_attention_item().number;

    let another_answer = task.try_handle(TaskCommand::AnswerAttention {
        attention,
        answer: AttentionAnswer::option(DecisionOption::ACCEPT),
    });
    let ready_signal = task.try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert!(
        matches!(another_answer, Err(TaskCommandRefusal::NoSuchOption { .. })),
        "{another_answer:?}"
    );
    assert!(
        matches!(
            ready_signal,
            Err(TaskCommandRefusal::NotAwaitingReadySignal { .. })
        ),
        "{ready_signal:?}"
    );
}

#[test]
fn nobody_signals_ready_a_step_whose_stack_is_being_saved() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);

    let refusal = task.try_handle(TaskCommand::SignalReady(ReadySignal::FromHuman));

    assert!(
        matches!(
            refusal,
            Err(TaskCommandRefusal::NotAwaitingReadySignal { .. })
        ),
        "{refusal:?}"
    );
}

#[test]
fn paused_task_begins_no_snapshot_and_finishes_the_one_it_has_begun() {
    let mut paused_before = task_with_a_ready_copy(TWO_STEPS);
    let mut paused_meanwhile = task_whose_agent_is_ready(TWO_STEPS);

    paused_before.handle(TaskCommand::Pause);
    paused_meanwhile.handle(result_of(DUMP, Some(0), false));
    paused_meanwhile.handle(TaskCommand::Pause);
    paused_meanwhile.handle(result_of(DUMP_THE_QUEUE, Some(0), false));
    finish_the_snapshot(&mut paused_meanwhile, true);

    assert!(
        paused_before
            .state()
            .holds_back(&paused_before.only_effect())
    );
    assert!(starts_a_turn(&paused_meanwhile));
    assert!(
        paused_meanwhile
            .state()
            .holds_back(&paused_meanwhile.only_effect())
    );
}

#[test]
fn step_left_by_the_human_during_the_snapshot_stops_it() {
    for (leave, step_after_it) in [(skip(), "polish"), (return_to("implement"), "implement")] {
        let mut task = task_whose_agent_is_ready(TWO_STEPS);

        let events = task.handle(leave);

        assert_eq!(kinds(&events)[1], snapshot_cancelled());
        assert_eq!(kinds(&events).last(), Some(&EventKind::StepEntered));
        assert_eq!(current_step_of(&task), Some(step_after_it));
        assert_eq!(task.state().attention_items(), []);
        assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
    }
}

#[test]
fn step_left_before_its_snapshot_has_begun_has_no_snapshot_to_stop() {
    let before_the_copy = task_created_with(STACK_WITH_A_STATE, TWO_STEPS);
    let mut during_the_base_gate = task_created_with(STACK_WITH_A_STATE, TWO_STEPS_WITH_A_GATE);
    during_the_base_gate.prepare_the_copy();
    assert!(matches!(
        during_the_base_gate.only_effect(),
        Effect::RunBaseGate { .. }
    ));

    for mut task in [before_the_copy, during_the_base_gate] {
        let events = task.handle(skip());

        assert!(
            !kinds(&events).contains(&snapshot_cancelled()),
            "{:?}",
            kinds(&events)
        );
        assert_eq!(current_step_of(&task), Some("polish"));
    }
}

#[test]
fn abandoned_task_saves_nothing_more() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);

    task.handle(TaskCommand::Abandon);

    assert_eq!(task.only_effect(), Effect::FoldCopy);
}

#[test]
fn snapshot_cut_by_a_restart_runs_again_from_its_first_command() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    task.handle(result_of(DUMP, Some(1), false));

    task.restart_the_daemon();

    assert_eq!(task.only_effect(), save_at_the_last_entry(&task));
    save_the_stack(&mut task);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.only_effect(), session_for("implement"));
}

#[test]
fn finished_snapshot_is_not_repeated_after_a_restart() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    save_the_stack(&mut task);

    task.restart_the_daemon();

    assert_eq!(task.only_effect(), session_for("implement"));
}

#[test]
fn failed_snapshot_still_waits_for_the_human_after_a_restart() {
    let mut task = task_with_a_failed_snapshot();

    task.restart_the_daemon();

    assert_eq!(task.effects(), []);
    question_of_the_only_item(&task);
}

#[test]
fn every_turn_remembers_the_state_its_stack_came_from() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    let entry_of_the_first_step = number_of_the_last_entry(&task);
    save_the_stack(&mut task);
    let first = task.start_the_due_turn();
    task.end_turn(first);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let entry_of_the_second_step = number_of_the_last_entry(&task);
    save_the_stack(&mut task);
    let third = task.start_the_due_turn();

    let of_the_first_step = SavedStackState {
        number: entry_of_the_first_step,
        moment: StackMoment::StartOfStep("implement".to_owned()),
    };
    let of_the_second_step = SavedStackState {
        number: entry_of_the_second_step,
        moment: StackMoment::StartOfStep("polish".to_owned()),
    };
    for (turn, state) in [
        (first, &of_the_first_step),
        (first + 1, &of_the_first_step),
        (third, &of_the_second_step),
    ] {
        assert_eq!(
            task.state().stack_state_at(RestorePoint::BeforeTurn(turn)),
            Ok(state)
        );
    }
    assert_eq!(
        task.state()
            .stack_state_at(RestorePoint::BeforeTurn(third + 1)),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
}

#[test]
fn task_tells_the_state_its_stack_came_from_until_it_is_closed() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    let entry = number_of_the_last_entry(&task);
    let before_the_snapshot = task.state().stack_state().cloned();

    save_the_stack(&mut task);
    let after_the_snapshot = task.state().stack_state().cloned();
    task.handle(TaskCommand::Abandon);

    assert_eq!(before_the_snapshot, None);
    assert_eq!(
        after_the_snapshot,
        Some(SavedStackState {
            number: entry,
            moment: StackMoment::StartOfStep("implement".to_owned()),
        })
    );
    assert_eq!(task.state().stack_state(), None);
}

#[test]
fn state_of_the_stack_is_unknown_to_the_turns_of_a_step_that_did_not_save_it() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    save_the_stack(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    fail_the_snapshot_on(&mut task, DUMP, Some(2), false);
    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    let turn = task.start_the_due_turn();

    assert_eq!(current_step_of(&task), Some("polish"));
    assert_eq!(
        task.state().stack_state_at(RestorePoint::BeforeTurn(turn)),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
    assert!(
        task.state()
            .stack_state_at(RestorePoint::BeforeTurn(turn - 1))
            .is_ok()
    );
}

#[test]
fn late_result_of_a_stopped_snapshot_is_written_without_a_step_and_moves_nothing() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    task.handle(TaskCommand::Stop);
    let state_before = task.state().clone();

    let events = [
        task.handle(result_of(DUMP, None, false)),
        finish_the_snapshot(&mut task, false),
    ]
    .concat();

    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event.occurrence.step.is_none()));
    assert_eq!(task.state(), &state_before);
}

#[test]
fn late_result_of_a_stopped_snapshot_does_not_answer_the_repeated_one() {
    let mut task = task_whose_agent_is_ready(TWO_STEPS);
    task.handle(TaskCommand::Stop);
    answer_the_only_item(&mut task, DecisionOption::RETRY);
    let state_before = task.state().clone();
    let late_result = Occurrence {
        task: Some(TASK_NUMBER),
        ..Occurrence::new(task.next_moment(), snapshot_finished(false))
    };

    task.append_without_applying(late_result);

    assert_eq!(task.folded_from_the_journal(), state_before);
}
