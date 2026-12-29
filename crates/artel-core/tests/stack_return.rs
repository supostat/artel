mod task_in_journal;

use artel_core::attention::{AttentionAnswer, AttentionItem, AttentionMatter, DecisionOption};
use artel_core::task::{
    Effect, ReadySignal, Remark, SavedStackState, TaskCommand, TaskCommandRefusal,
};
use artel_proto::{
    AttentionReason, CheckKind, Event, EventKind, MessageDelivery, Occurrence,
    ReasonToLeaveTheStack, RestorePoint, StackMoment, StepLeave, StepMode, TaskOutcome,
};
use task_in_journal::{DemoProject, TASK_NUMBER, TaskInJournal, kinds};

const DUMP: &str = "make dump";
const LOAD: &str = "make load";
const LOAD_THE_QUEUE: &str = "make load-queue";
const PREVIOUS_FILES: &str = "refs/checkpoints/1/before-restore";
const RETURNED_FILES: &str = "refs/checkpoints/1/returned";

const STACK_WITH_A_STATE: &str = r#"
[worktree]
snapshot = ["make dump"]
restore = ["make load", "make load-queue"]
"#;

const TWO_DIALOGS: &str = r#"
name = "feature"

[[step]]
id = "implement"
instruction = "Реализуй."
mode = "dialog"

[[step]]
id = "polish"
instruction = "Доделай."
mode = "dialog"
"#;

const ONLY_STEP: &str = r#"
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
approve = "always"
"#;

const BEFORE_THE_FIRST_TURN: RestorePoint = RestorePoint::BeforeTurn(1);
const BEFORE_THE_SECOND_TURN: RestorePoint = RestorePoint::BeforeTurn(2);

fn task_created_with(project_config: &str, template: &str) -> TaskInJournal {
    let mut task = TaskInJournal::created_in(DemoProject::with_config_and_feature_template(
        project_config,
        template,
    ));
    task.prepare_the_copy();
    task.open_session_for("implement", "claude");
    task
}

fn task_after_two_turns() -> TaskInJournal {
    let mut task = task_created_with(STACK_WITH_A_STATE, TWO_DIALOGS);
    save_the_stack_of_the_step(&mut task);
    run_a_turn(&mut task);
    run_a_turn(&mut task);
    task
}

fn task_with_a_red_save_before_the_restore() -> TaskInJournal {
    let mut task = task_after_two_turns();
    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);
    fail_to_save_the_stack(&mut task, Some(2), false);
    task
}

fn task_that_returns_its_files() -> TaskInJournal {
    let mut task = task_after_two_turns();
    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);
    save_the_stack_before_the_restore(&mut task);
    task
}

fn task_whose_files_git_did_not_return() -> TaskInJournal {
    let mut task = task_that_returns_its_files();
    keep_the_previous_files(&mut task);
    task.handle_with_output(
        TaskCommand::RecordFilesNotReturned,
        "git read-tree failed: No space left on device",
    );
    task
}

fn task_that_returns_its_stack() -> TaskInJournal {
    let mut task = task_that_returns_its_files();
    return_the_files(&mut task);
    task
}

fn task_with_an_unreturned_stack() -> TaskInJournal {
    let mut task = task_that_returns_its_stack();
    fail_to_return_the_stack(&mut task, Some(3), false);
    task
}

fn run_a_turn(task: &mut TaskInJournal) {
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    let turn = task.start_the_due_turn();
    task.end_turn(turn);
}

fn number_of_the_last(task: &TaskInJournal, is_sought: impl Fn(&EventKind) -> bool) -> u64 {
    task.events()
        .iter()
        .rfind(|event| is_sought(&event.occurrence.kind))
        .unwrap()
        .sequence_number
}

fn last_entry(task: &TaskInJournal) -> u64 {
    number_of_the_last(task, |kind| *kind == EventKind::StepEntered)
}

fn last_restore(task: &TaskInJournal) -> u64 {
    number_of_the_last(task, |kind| {
        matches!(kind, EventKind::RestoreRequested { .. })
    })
}

fn result_of_the_dump(exit_code: Option<i32>, timed_out: bool) -> TaskCommand {
    TaskCommand::RecordStackSnapshotCommand {
        command: DUMP.to_owned(),
        exit_code,
        timed_out,
        duration_milliseconds: 15,
    }
}

fn result_of_the_load(command: &str, exit_code: Option<i32>, timed_out: bool) -> TaskCommand {
    TaskCommand::RecordStackRestoreCommand {
        command: command.to_owned(),
        exit_code,
        timed_out,
        duration_milliseconds: 15,
    }
}

fn save_with_the_number(task: &mut TaskInJournal, number: u64) -> Vec<Event> {
    assert_eq!(task.only_effect(), Effect::SaveStackState { number });
    task.handle(result_of_the_dump(Some(0), false));
    task.handle(TaskCommand::RecordStackSnapshotFinished { passed: true })
}

fn save_the_stack_of_the_step(task: &mut TaskInJournal) {
    let entry = last_entry(task);
    save_with_the_number(task, entry);
}

fn save_the_stack_before_the_restore(task: &mut TaskInJournal) {
    let restore = last_restore(task);
    save_with_the_number(task, restore);
}

fn request_the_restore(task: &mut TaskInJournal, to: RestorePoint) -> Vec<Event> {
    task.handle(TaskCommand::RequestRestore { to })
}

fn fail_to_save_the_stack(
    task: &mut TaskInJournal,
    exit_code: Option<i32>,
    timed_out: bool,
) -> Vec<Event> {
    task.handle_with_output(
        result_of_the_dump(exit_code, timed_out),
        "connection refused",
    );
    task.handle(TaskCommand::RecordStackSnapshotFinished { passed: false })
}

fn keep_the_previous_files(task: &mut TaskInJournal) -> Vec<Event> {
    task.let_happen(EventKind::CheckpointSaved {
        reference: PREVIOUS_FILES.to_owned(),
        commit: Some("c0ffee".to_owned()),
    })
}

fn files_returned() -> EventKind {
    EventKind::CheckpointRestored {
        reference: RETURNED_FILES.to_owned(),
    }
}

fn return_the_files(task: &mut TaskInJournal) -> Vec<Event> {
    keep_the_previous_files(task);
    task.let_happen(files_returned())
}

fn return_the_stack(task: &mut TaskInJournal) -> Vec<Event> {
    for command in [LOAD, LOAD_THE_QUEUE] {
        task.handle(result_of_the_load(command, Some(0), false));
    }
    task.handle(TaskCommand::RecordStackRestoreFinished { passed: true })
}

fn fail_to_return_the_stack(
    task: &mut TaskInJournal,
    exit_code: Option<i32>,
    timed_out: bool,
) -> Vec<Event> {
    task.handle_with_output(
        result_of_the_load(LOAD, exit_code, timed_out),
        "no such dump",
    );
    task.handle(TaskCommand::RecordStackRestoreFinished { passed: false })
}

fn restore_whole(task: &mut TaskInJournal, to: RestorePoint) {
    request_the_restore(task, to);
    save_the_stack_before_the_restore(task);
    return_the_files(task);
    return_the_stack(task);
}

fn files_of_the_last_restore_to(task: &TaskInJournal, to: RestorePoint) -> Effect {
    Effect::ReturnFiles {
        number: last_restore(task),
        to,
    }
}

fn stack_of_the_last_restore(task: &TaskInJournal, state: u64) -> Effect {
    Effect::ReturnStackState {
        number: last_restore(task),
        state,
    }
}

fn saved_at_the_start_of(step: &str, number: u64) -> SavedStackState {
    SavedStackState {
        number,
        moment: StackMoment::StartOfStep(step.to_owned()),
    }
}

fn state_before_the_next_turn(
    task: &mut TaskInJournal,
) -> Result<SavedStackState, ReasonToLeaveTheStack> {
    run_a_turn(task);
    let turn = task.state().last_turn();
    task.state()
        .stack_state_at(RestorePoint::BeforeTurn(turn))
        .cloned()
}

fn item_about(task: &TaskInJournal, reason: AttentionReason) -> AttentionItem {
    let item = task.only_attention_item();
    assert_eq!(item.matter.reason(), reason);
    item
}

fn question_of(item: &AttentionItem) -> String {
    item.matter.decision_point().unwrap().question.clone()
}

fn options_of(item: &AttentionItem) -> Vec<String> {
    let options = &item.matter.decision_point().unwrap().options;
    options.iter().map(|option| option.id.clone()).collect()
}

fn output_of(task: &TaskInJournal, item: &AttentionItem) -> Option<String> {
    let (AttentionMatter::RestoreHeld { output, .. }
    | AttentionMatter::StackRestoreFailed { output, .. }) = &item.matter
    else {
        panic!("{item:?}");
    };
    output.as_ref().map(|output| task.body_text(output))
}

fn answer_the_only_item(task: &mut TaskInJournal, option: &str) -> Vec<Event> {
    let attention = task.only_attention_item().number;
    task.answer(attention, option)
}

fn raised(reason: AttentionReason) -> EventKind {
    EventKind::AttentionRaised { reason }
}

fn cancelled(check: CheckKind) -> EventKind {
    EventKind::CheckCancelled { check }
}

fn restore_is_not_over(refusal: &Result<Vec<Event>, TaskCommandRefusal>) -> bool {
    matches!(refusal, Err(TaskCommandRefusal::RestoreIsNotOver { .. }))
}

#[test]
fn restore_saves_the_present_stack_returns_the_files_and_then_the_stack() {
    let mut task = task_after_two_turns();
    let entry = last_entry(&task);

    let requested = request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);
    assert_eq!(
        kinds(&requested),
        [EventKind::RestoreRequested {
            to: BEFORE_THE_SECOND_TURN
        }]
    );
    save_the_stack_before_the_restore(&mut task);
    assert_eq!(
        task.only_effect(),
        files_of_the_last_restore_to(&task, BEFORE_THE_SECOND_TURN)
    );
    return_the_files(&mut task);
    assert_eq!(task.only_effect(), stack_of_the_last_restore(&task, entry));
    return_the_stack(&mut task);

    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Ok(saved_at_the_start_of("implement", entry))
    );
}

#[test]
fn point_of_an_earlier_step_returns_the_stack_that_step_began_with() {
    let mut task = task_after_two_turns();
    let entry_of_the_first_step = last_entry(&task);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    save_the_stack_of_the_step(&mut task);
    run_a_turn(&mut task);

    restore_whole(&mut task, BEFORE_THE_FIRST_TURN);

    assert_eq!(
        state_before_the_next_turn(&mut task),
        Ok(saved_at_the_start_of("implement", entry_of_the_first_step))
    );
    assert_eq!(task.state().current_step().unwrap().id, "polish");
}

#[test]
fn point_saved_before_a_restore_returns_the_stack_saved_then() {
    let mut task = task_after_two_turns();
    restore_whole(&mut task, BEFORE_THE_FIRST_TURN);
    let first_restore = last_restore(&task);
    let before_the_first_restore = RestorePoint::BeforeRestore(first_restore);

    request_the_restore(&mut task, before_the_first_restore);
    save_the_stack_before_the_restore(&mut task);
    return_the_files(&mut task);

    assert_eq!(
        task.only_effect(),
        stack_of_the_last_restore(&task, first_restore)
    );
    return_the_stack(&mut task);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Ok(SavedStackState {
            number: first_restore,
            moment: StackMoment::BeforeRestore(first_restore),
        })
    );
}

#[test]
fn stack_is_not_returned_to_a_point_it_was_not_saved_for() {
    let mut without_the_keys = task_created_with("", TWO_DIALOGS);
    run_a_turn(&mut without_the_keys);
    let mut without_the_point = task_after_two_turns();

    for (task, reason) in [
        (
            &mut without_the_keys,
            ReasonToLeaveTheStack::NeverSavedByTheTask,
        ),
        (
            &mut without_the_point,
            ReasonToLeaveTheStack::NotSavedForThePoint,
        ),
    ] {
        let point = RestorePoint::BeforeTurn(9);
        assert_eq!(task.state().stack_state_at(point), Err(reason));
        let refusal = task.try_handle(TaskCommand::RequestRestore { to: point });
        assert!(
            matches!(
                refusal,
                Err(TaskCommandRefusal::StackNotSavedForThePoint { .. })
            ),
            "{refusal:?}"
        );
    }
}

#[test]
fn stack_is_unknown_after_the_files_alone_were_returned_until_the_next_step() {
    let mut task = task_after_two_turns();

    task.let_happen(files_returned());

    assert_eq!(
        state_before_the_next_turn(&mut task),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    save_the_stack_of_the_step(&mut task);
    let entry = last_entry(&task);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Ok(saved_at_the_start_of("polish", entry))
    );
}

#[test]
fn restore_is_held_when_the_present_stack_is_not_saved() {
    for (exit_code, timed_out, cause) in [
        (Some(2), false, "`make dump` exited with code 2"),
        (None, false, "`make dump` was terminated by a signal"),
        (
            None,
            true,
            "`make dump` was stopped because it ran longer than its time limit",
        ),
    ] {
        let mut task = task_after_two_turns();
        request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);

        let events = fail_to_save_the_stack(&mut task, exit_code, timed_out);

        assert_eq!(
            kinds(&events),
            [
                EventKind::CheckFinished {
                    check: CheckKind::StackSnapshot,
                    passed: false,
                },
                raised(AttentionReason::RestoreHeld),
            ]
        );
        assert_eq!(task.effects(), []);
        let item = item_about(&task, AttentionReason::RestoreHeld);
        assert_eq!(
            question_of(&item),
            format!(
                "The restore to the point before turn 2 is held and nothing has changed yet. \
                 The present stack was not saved: {cause}. \
                 If you go on without saving it, nothing will bring it back. \
                 Save it again, go on without it or cancel the restore?"
            )
        );
        assert_eq!(options_of(&item), ["retry", "continue", "cancel"]);
        assert_eq!(
            output_of(&task, &item).as_deref(),
            Some("connection refused")
        );
    }
}

#[test]
fn keys_taken_out_of_the_settings_hold_the_restore_too() {
    let mut task = task_after_two_turns();
    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);

    task.handle(TaskCommand::RecordStackSnapshotFinished { passed: false });

    let question = question_of(&item_about(&task, AttentionReason::RestoreHeld));
    assert!(
        question.contains("the settings of the project no longer name the commands"),
        "{question}"
    );
}

#[test]
fn held_restore_saves_the_stack_again_under_the_same_number() {
    let mut task = task_with_a_red_save_before_the_restore();

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(task.state().attention_items(), []);
    save_the_stack_before_the_restore(&mut task);
    assert_eq!(
        task.only_effect(),
        files_of_the_last_restore_to(&task, BEFORE_THE_SECOND_TURN)
    );
}

#[test]
fn held_restore_goes_on_without_the_stack_and_the_point_before_it_has_files_only() {
    let mut task = task_with_a_red_save_before_the_restore();
    let entry = last_entry(&task);

    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    assert_eq!(
        task.only_effect(),
        files_of_the_last_restore_to(&task, BEFORE_THE_SECOND_TURN)
    );
    return_the_files(&mut task);
    assert_eq!(task.only_effect(), stack_of_the_last_restore(&task, entry));
    return_the_stack(&mut task);
    let point = RestorePoint::BeforeRestore(last_restore(&task));
    assert_eq!(
        task.state().stack_state_at(point),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
}

#[test]
fn cancelled_restore_leaves_the_task_as_it_was() {
    for mut task in [
        task_with_a_red_save_before_the_restore(),
        task_whose_files_git_did_not_return(),
    ] {
        let entry = last_entry(&task);

        let events = answer_the_only_item(&mut task, DecisionOption::CANCEL);

        assert_eq!(kinds(&events)[1..], [EventKind::RestoreCancelled]);
        assert_eq!(task.effects(), []);
        assert_eq!(task.state().attention_items(), []);
        assert_eq!(
            state_before_the_next_turn(&mut task),
            Ok(saved_at_the_start_of("implement", entry))
        );
    }
}

#[test]
fn restore_is_held_when_git_does_not_return_the_files() {
    let task = task_whose_files_git_did_not_return();

    assert_eq!(task.effects(), []);
    let item = item_about(&task, AttentionReason::RestoreHeld);
    assert_eq!(
        question_of(&item),
        format!(
            "The restore to the point before turn 2 is held: git could not return the files. \
             The files as they were are kept in `{PREVIOUS_FILES}`. \
             Try again or cancel the restore?"
        )
    );
    assert_eq!(options_of(&item), ["retry", "cancel"]);
    assert_eq!(
        output_of(&task, &item).as_deref(),
        Some("git read-tree failed: No space left on device")
    );
}

#[test]
fn restore_held_before_the_files_were_touched_says_so() {
    let mut task = task_that_returns_its_files();

    task.handle_with_output(
        TaskCommand::RecordFilesNotReturned,
        "git commit-tree failed",
    );

    let question = question_of(&item_about(&task, AttentionReason::RestoreHeld));
    assert!(
        question.contains("The files were not touched."),
        "{question}"
    );
}

#[test]
fn files_are_returned_again_without_another_save_of_the_stack() {
    let mut task = task_whose_files_git_did_not_return();
    let attention = task.only_attention_item().number;
    let without_the_files = task.try_handle(TaskCommand::AnswerAttention {
        attention,
        answer: AttentionAnswer::option(DecisionOption::CONTINUE),
    });
    assert!(
        matches!(
            without_the_files,
            Err(TaskCommandRefusal::NoSuchOption { .. })
        ),
        "{without_the_files:?}"
    );

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(
        task.only_effect(),
        files_of_the_last_restore_to(&task, BEFORE_THE_SECOND_TURN)
    );
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn restore_stopped_while_the_stack_is_saved_is_cancelled_at_once() {
    let mut task = task_after_two_turns();
    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);

    let events = task.handle(TaskCommand::Stop);

    assert_eq!(
        kinds(&events),
        [
            cancelled(CheckKind::StackSnapshot),
            EventKind::RestoreCancelled
        ]
    );
    assert_eq!(task.effects(), []);
    assert_eq!(task.state().attention_items(), []);
}

#[test]
fn restore_stopped_while_git_works_does_not_touch_the_stack_after_it() {
    let mut task = task_that_returns_its_files();

    let events = task.handle(TaskCommand::Stop);
    let second_stop = task.try_handle(TaskCommand::Stop);
    let after_the_files = return_the_files(&mut task);

    assert_eq!(kinds(&events), [cancelled(CheckKind::StackRestore)]);
    assert!(
        matches!(second_stop, Err(TaskCommandRefusal::NothingToStop { .. })),
        "{second_stop:?}"
    );
    assert_eq!(
        kinds(&after_the_files),
        [
            files_returned(),
            raised(AttentionReason::StackRestoreFailed)
        ]
    );
    assert_eq!(task.effects(), []);
}

#[test]
fn stack_that_did_not_return_leaves_the_decision_to_the_human() {
    for (exit_code, timed_out, cause) in [
        (Some(3), false, "`make load` exited with code 3"),
        (
            None,
            true,
            "`make load` was stopped because it ran longer than its time limit",
        ),
    ] {
        let mut task = task_that_returns_its_stack();

        fail_to_return_the_stack(&mut task, exit_code, timed_out);

        assert_eq!(task.effects(), []);
        let item = item_about(&task, AttentionReason::StackRestoreFailed);
        assert_eq!(
            question_of(&item),
            format!(
                "The files are back at the point before turn 2, but the stack is not: {cause}. \
                 Return the stack again, leave it as it is or abandon the task?"
            )
        );
        assert_eq!(options_of(&item), ["retry", "continue", "abandon"]);
        assert_eq!(output_of(&task, &item).as_deref(), Some("no such dump"));
    }
}

#[test]
fn stopped_and_unnamed_restore_commands_leave_the_decision_to_the_human_too() {
    let mut stopped = task_that_returns_its_stack();
    let mut without_the_keys = task_that_returns_its_stack();

    let events = stopped.handle(TaskCommand::Stop);
    without_the_keys.handle(TaskCommand::RecordStackRestoreFinished { passed: false });

    assert_eq!(
        kinds(&events),
        [
            cancelled(CheckKind::StackRestore),
            raised(AttentionReason::StackRestoreFailed)
        ]
    );
    for (task, cause) in [
        (stopped, "the human stopped the commands"),
        (
            without_the_keys,
            "the settings of the project no longer name the commands",
        ),
    ] {
        let question = question_of(&item_about(&task, AttentionReason::StackRestoreFailed));
        assert!(question.contains(cause), "{question}");
        assert_eq!(task.effects(), []);
    }
}

#[test]
fn unreturned_stack_is_returned_again_by_the_whole_list() {
    let mut task = task_with_an_unreturned_stack();
    let entry = last_entry(&task);

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert_eq!(task.only_effect(), stack_of_the_last_restore(&task, entry));
    assert_eq!(task.state().attention_items(), []);
    return_the_stack(&mut task);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Ok(saved_at_the_start_of("implement", entry))
    );
}

#[test]
fn stack_left_as_it_is_after_a_failed_restore_is_unknown() {
    let mut task = task_with_an_unreturned_stack();

    answer_the_only_item(&mut task, DecisionOption::CONTINUE);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
}

#[test]
fn task_is_abandoned_at_an_unreturned_stack() {
    let mut task = task_with_an_unreturned_stack();

    answer_the_only_item(&mut task, DecisionOption::ABANDON);

    assert_eq!(task.state().outcome(), Some(TaskOutcome::Abandoned));
    assert_eq!(task.only_effect(), Effect::FoldCopy);
}

#[test]
fn restore_from_an_unreturned_stack_saves_no_stack_and_its_success_closes_the_item() {
    let mut task = task_with_an_unreturned_stack();
    let entry = last_entry(&task);

    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);

    assert_eq!(
        task.only_effect(),
        files_of_the_last_restore_to(&task, BEFORE_THE_FIRST_TURN)
    );
    return_the_files(&mut task);
    item_about(&task, AttentionReason::StackRestoreFailed);
    assert_eq!(task.only_effect(), stack_of_the_last_restore(&task, entry));
    return_the_stack(&mut task);
    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        task.state()
            .stack_state_at(RestorePoint::BeforeRestore(last_restore(&task))),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
}

#[test]
fn cancelled_restore_from_an_unreturned_stack_leaves_the_item_open() {
    let mut task = task_with_an_unreturned_stack();
    let unreturned = task.only_attention_item();
    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);
    task.handle(TaskCommand::RecordFilesNotReturned);
    let held = task
        .state()
        .attention_items()
        .into_iter()
        .find(|item| item.matter.reason() == AttentionReason::RestoreHeld)
        .unwrap();

    task.answer(held.number, DecisionOption::CANCEL);

    assert_eq!(task.only_attention_item(), unreturned);
    assert_eq!(task.effects(), []);
}

#[test]
fn restore_that_fails_from_an_unreturned_stack_asks_about_itself_alone() {
    let mut task = task_with_an_unreturned_stack();
    let earlier = task.only_attention_item().number;
    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);
    return_the_files(&mut task);

    fail_to_return_the_stack(&mut task, Some(4), false);

    let item = item_about(&task, AttentionReason::StackRestoreFailed);
    assert_ne!(item.number, earlier);
    assert!(
        question_of(&item).contains("the point before turn 1"),
        "{item:?}"
    );
}

#[test]
fn files_returned_alone_close_the_item_about_the_unreturned_stack() {
    let mut task = task_with_an_unreturned_stack();

    task.let_happen(files_returned());

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(
        state_before_the_next_turn(&mut task),
        Err(ReasonToLeaveTheStack::NotSavedForThePoint)
    );
}

#[test]
fn nothing_that_moves_the_step_is_taken_until_the_restore_is_over() {
    let mut saves_the_stack = task_after_two_turns();
    request_the_restore(&mut saves_the_stack, BEFORE_THE_SECOND_TURN);
    for mut task in [
        saves_the_stack,
        task_with_a_red_save_before_the_restore(),
        task_that_returns_its_files(),
        task_whose_files_git_did_not_return(),
        task_that_returns_its_stack(),
        task_with_an_unreturned_stack(),
    ] {
        let plan = task.state().step_plan();
        for command in [
            TaskCommand::SignalReady(ReadySignal::FromHuman),
            TaskCommand::LeaveStep(StepLeave::Skip),
            TaskCommand::LeaveStep(StepLeave::Return {
                to: "implement".to_owned(),
                remark: None,
            }),
            TaskCommand::ChangeSteps(plan),
            TaskCommand::ApproveStep,
            TaskCommand::RejectStep,
        ] {
            let refusal = task.try_handle(command.clone());
            assert!(restore_is_not_over(&refusal), "{command:?}: {refusal:?}");
        }
    }
}

#[test]
fn another_restore_is_taken_only_at_an_unreturned_stack() {
    let mut saves_the_stack = task_after_two_turns();
    request_the_restore(&mut saves_the_stack, BEFORE_THE_SECOND_TURN);
    for mut task in [
        saves_the_stack,
        task_with_a_red_save_before_the_restore(),
        task_that_returns_its_files(),
        task_whose_files_git_did_not_return(),
        task_that_returns_its_stack(),
    ] {
        let refusal = task.try_handle(TaskCommand::RequestRestore {
            to: BEFORE_THE_FIRST_TURN,
        });
        assert!(restore_is_not_over(&refusal), "{refusal:?}");
        assert!(task.state().refuse_a_restore().is_err());
    }
    assert!(
        task_with_an_unreturned_stack()
            .state()
            .refuse_a_restore()
            .is_ok()
    );
}

#[test]
fn closed_task_takes_no_restore() {
    let mut task = task_after_two_turns();
    task.handle(TaskCommand::Abandon);

    let refusal = task.try_handle(TaskCommand::RequestRestore {
        to: BEFORE_THE_FIRST_TURN,
    });

    assert!(
        matches!(refusal, Err(TaskCommandRefusal::TaskClosed { .. })),
        "{refusal:?}"
    );
}

#[test]
fn answers_to_other_items_wait_for_the_end_of_the_restore() {
    let mut task = task_created_with(STACK_WITH_A_STATE, APPROVED_STEP);
    save_the_stack_of_the_step(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    let approval = item_about(&task, AttentionReason::Approval).number;
    let approve = TaskCommand::AnswerAttention {
        attention: approval,
        answer: AttentionAnswer::option(DecisionOption::APPROVE),
    };

    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);
    let refusal = task.try_handle(approve.clone());
    save_the_stack_before_the_restore(&mut task);
    return_the_files(&mut task);
    return_the_stack(&mut task);

    assert!(restore_is_not_over(&refusal), "{refusal:?}");
    assert_eq!(
        item_about(&task, AttentionReason::Approval).number,
        approval
    );
    task.handle(approve);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn item_about_the_unreturned_stack_waits_for_the_end_of_the_next_restore() {
    let mut task = task_with_an_unreturned_stack();
    let unreturned = task.only_attention_item().number;
    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);

    let refusal = task.try_handle(TaskCommand::AnswerAttention {
        attention: unreturned,
        answer: AttentionAnswer::option(DecisionOption::CONTINUE),
    });

    assert!(restore_is_not_over(&refusal), "{refusal:?}");
}

#[test]
fn words_of_the_human_are_taken_during_the_restore_and_reach_the_next_turn() {
    let mut task = task_that_returns_its_files();

    task.queue_message(MessageDelivery::Now, "Начни с журнала.");
    task.handle(TaskCommand::SwitchMode {
        mode: StepMode::Auto,
    });
    task.handle(TaskCommand::Pause);
    task.handle(TaskCommand::Resume);
    return_the_files(&mut task);
    let while_the_stack_returns = task.effects();
    return_the_stack(&mut task);

    assert_eq!(
        while_the_stack_returns,
        [stack_of_the_last_restore(&task, last_entry(&task))]
    );
    assert_eq!(task.due_prompt().messages.len(), 1);
}

#[test]
fn remark_about_a_step_under_review_is_taken_during_the_restore() {
    let mut task = task_created_with(STACK_WITH_A_STATE, APPROVED_STEP);
    save_the_stack_of_the_step(&mut task);
    task.run_a_turn_with_the_ready_signal_of_the_agent();
    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);

    task.handle(TaskCommand::AddRemark(Remark {
        text: "Верни прежний курсор.".to_owned(),
        place: None,
    }));

    assert_eq!(task.state().remarks().len(), 1);
}

#[test]
fn restore_asked_for_on_a_pause_goes_to_its_end() {
    let mut task = task_after_two_turns();
    task.handle(TaskCommand::Pause);

    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);

    let assert_goes_on = |task: &TaskInJournal| {
        assert!(!task.holds_back_its_only_effect());
    };
    assert_goes_on(&task);
    save_the_stack_before_the_restore(&mut task);
    assert_goes_on(&task);
    return_the_files(&mut task);
    assert_goes_on(&task);
    return_the_stack(&mut task);
    task.queue_message(MessageDelivery::AfterTurn, "Продолжай.");
    assert!(task.holds_back_its_only_effect());
}

#[test]
fn every_part_of_a_restore_asked_for_by_an_unverified_line_waits_for_the_answer() {
    let mut saving_the_stack = task_after_two_turns();
    request_the_restore(&mut saving_the_stack, BEFORE_THE_SECOND_TURN);

    for mut task in [
        saving_the_stack,
        task_that_returns_its_files(),
        task_that_returns_its_stack(),
    ] {
        let awaited = task.only_effect();
        task.ask_the_human_about_the_journal_of_the_project();
        task.restart_the_daemon();

        assert_eq!(task.only_effect(), awaited);
        assert!(task.holds_back_its_only_effect(), "{awaited:?}");
        task.accept_the_journal_of_the_project();
        assert_eq!(task.only_effect(), awaited);
        assert!(!task.holds_back_its_only_effect(), "{awaited:?}");
    }
}

#[test]
fn restore_asked_for_after_the_question_about_the_journal_goes_to_its_end() {
    let mut task = task_after_two_turns();
    task.ask_the_human_about_the_journal_of_the_project();

    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);
    for finish_the_part in [
        save_the_stack_before_the_restore,
        |task: &mut TaskInJournal| {
            return_the_files(task);
        },
        |task: &mut TaskInJournal| {
            return_the_stack(task);
        },
    ] {
        assert!(!task.holds_back_its_only_effect());
        finish_the_part(&mut task);
    }

    assert!(!task.state().holds_the_step_for_a_restore());
}

#[test]
fn stack_the_human_returns_again_waits_when_its_restore_was_asked_for_by_an_unverified_line() {
    let mut task = task_with_an_unreturned_stack();
    task.ask_the_human_about_the_journal_of_the_project();

    answer_the_only_item(&mut task, DecisionOption::RETRY);

    assert!(matches!(
        task.only_effect(),
        Effect::ReturnStackState { .. }
    ));
    assert!(task.holds_back_its_only_effect());
    task.accept_the_journal_of_the_project();
    assert!(!task.holds_back_its_only_effect());
}

#[test]
fn finished_step_does_not_close_the_task_while_the_restore_is_not_over() {
    let mut task = task_created_with(STACK_WITH_A_STATE, ONLY_STEP);
    save_the_stack_of_the_step(&mut task);
    let turn = task.start_the_due_turn();
    task.handle(TaskCommand::SignalReady(ReadySignal::FromAgent { turn }));
    task.handle(TaskCommand::Pause);
    task.end_turn(turn);
    request_the_restore(&mut task, BEFORE_THE_FIRST_TURN);

    task.handle(TaskCommand::Resume);
    let while_the_stack_is_saved = task.state().outcome();
    save_the_stack_before_the_restore(&mut task);
    return_the_files(&mut task);
    let while_the_stack_returns = task.state().outcome();
    return_the_stack(&mut task);

    assert_eq!(while_the_stack_is_saved, None);
    assert_eq!(while_the_stack_returns, None);
    assert_eq!(task.state().outcome(), Some(TaskOutcome::Done));
}

#[test]
fn snapshot_the_step_owes_waits_for_the_restore_and_is_not_mixed_up_with_its_own() {
    let mut task = task_after_two_turns();
    task.handle(TaskCommand::Pause);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    let entry = last_entry(&task);
    let owed = Effect::SaveStackState { number: entry };
    assert_eq!(task.only_effect(), owed);

    restore_whole(&mut task, BEFORE_THE_SECOND_TURN);

    assert_eq!(task.only_effect(), owed);
    assert!(task.holds_back(&owed));
}

#[test]
fn step_that_owes_its_snapshot_stays_so_when_the_restore_is_stopped() {
    let mut task = task_after_two_turns();
    task.handle(TaskCommand::Pause);
    task.handle(TaskCommand::SignalReady(ReadySignal::FromHuman));
    let entry = last_entry(&task);
    request_the_restore(&mut task, BEFORE_THE_SECOND_TURN);

    task.handle(TaskCommand::Stop);

    assert_eq!(task.state().attention_items(), []);
    assert_eq!(task.only_effect(), Effect::SaveStackState { number: entry });
}

#[test]
fn work_of_the_restore_cut_by_a_restart_begins_anew() {
    let mut saves_the_stack = task_after_two_turns();
    request_the_restore(&mut saves_the_stack, BEFORE_THE_SECOND_TURN);
    saves_the_stack.handle(result_of_the_dump(Some(1), false));
    let mut returns_the_files = task_that_returns_its_files();
    keep_the_previous_files(&mut returns_the_files);
    let mut returns_the_stack = task_that_returns_its_stack();
    returns_the_stack.handle(result_of_the_load(LOAD, Some(1), false));

    let restore = last_restore(&saves_the_stack);
    let entry = last_entry(&returns_the_stack);
    for task in [
        &mut saves_the_stack,
        &mut returns_the_files,
        &mut returns_the_stack,
    ] {
        task.restart_the_daemon();
    }

    save_with_the_number(&mut saves_the_stack, restore);
    assert_eq!(saves_the_stack.state().attention_items(), []);
    assert_eq!(
        returns_the_files.only_effect(),
        files_of_the_last_restore_to(&returns_the_files, BEFORE_THE_SECOND_TURN)
    );
    assert!(
        returns_the_files
            .state()
            .has_kept_the_previous_files_of(last_restore(&returns_the_files))
    );
    assert_eq!(
        returns_the_stack.only_effect(),
        stack_of_the_last_restore(&returns_the_stack, entry)
    );
    return_the_stack(&mut returns_the_stack);
    assert_eq!(returns_the_stack.state().attention_items(), []);
}

#[test]
fn held_and_unreturned_restores_still_wait_for_the_human_after_a_restart() {
    for mut task in [
        task_with_a_red_save_before_the_restore(),
        task_whose_files_git_did_not_return(),
        task_with_an_unreturned_stack(),
    ] {
        let item = task.only_attention_item();

        task.restart_the_daemon();

        assert_eq!(task.only_attention_item(), item);
        assert_eq!(task.effects(), []);
    }
}

#[test]
fn abandoned_task_forgets_its_restore() {
    for mut task in [
        task_that_returns_its_files(),
        task_that_returns_its_stack(),
        task_with_an_unreturned_stack(),
    ] {
        task.handle(TaskCommand::Abandon);

        assert_eq!(task.only_effect(), Effect::FoldCopy);
        assert_eq!(task.state().attention_items(), []);
    }
}

#[test]
fn late_result_of_a_stopped_restore_is_written_without_a_step_and_moves_nothing() {
    let mut task = task_that_returns_its_stack();
    task.handle(TaskCommand::Stop);
    let state_before = task.state().clone();

    let events = [
        task.handle(result_of_the_load(LOAD, None, false)),
        task.handle(TaskCommand::RecordStackRestoreFinished { passed: false }),
    ]
    .concat();

    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event.occurrence.step.is_none()));
    assert_eq!(task.state(), &state_before);
}

#[test]
fn late_result_of_a_stopped_restore_does_not_answer_the_repeated_one() {
    let mut task = task_that_returns_its_stack();
    task.handle(TaskCommand::Stop);
    answer_the_only_item(&mut task, DecisionOption::RETRY);
    let state_before = task.state().clone();
    let late_result = Occurrence {
        task: Some(TASK_NUMBER),
        ..Occurrence::new(
            task.next_moment(),
            EventKind::CheckFinished {
                check: CheckKind::StackRestore,
                passed: true,
            },
        )
    };

    task.append_without_applying(late_result);

    assert_eq!(task.folded_from_the_journal(), state_before);
}
