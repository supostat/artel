#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/journal_in_the_past/mod.rs"]
mod journal_in_the_past;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use artel_proto::Event;
use daemon_stage::{git, write};
use jiff::{SignedDuration, Timestamp};
use journal_in_the_past::leave_without_the_daemon_for;
use task_console::{artel, arteld, printed_by};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named};

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const STEP_WITH_A_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["sh check.sh"]
base_gate = false
"#;

const CHECK_SCRIPT: &str = r#"for part in 1 2 3 4 5; do echo "checked part $part"; done
if test -f fixed.txt; then
    echo "all parts hold"
else
    echo "fixed.txt is missing" >&2
    exit 7
fi
"#;

const SECONDS_IN_AN_HOUR: i64 = 60 * 60;
const SECONDS_IN_A_DAY: i64 = 24 * SECONDS_IN_AN_HOUR;

fn stage_with_a_task(stage: TaskStage, steps: &str) -> TaskStage {
    stage.write_workflow("feature", steps);
    printed_by(
        &stage,
        &["project", "add", "web", "web-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage
}

fn number_of_the_message(events: &[Event], position: usize) -> u64 {
    events_named(events, "message_queued")[position].sequence_number
}

#[test]
fn queue_of_messages_is_filled_edited_and_emptied_with_the_commands_of_artel() {
    let stage = stage_with_a_task(
        TaskStage::with_one_agent(arteld(), "message-during-turn"),
        STEP_WITHOUT_A_GATE,
    );
    stage.events_with_attention(1, "permission");

    let sent = printed_by(&stage, &["session", "send", "web/1", "Keep a cursor"]);
    let sent_second = printed_by(
        &stage,
        &["session", "send", "web/1", "Forget this one\nand this line"],
    );
    let events = stage.events_with(2, "message_queued");
    let first = number_of_the_message(&events, 0);
    let second = number_of_the_message(&events, 1);
    let listed = printed_by(&stage, &["queue", "list", "web/1"]);
    let edited = printed_by(
        &stage,
        &[
            "queue",
            "edit",
            "web/1",
            &first.to_string(),
            "Keep one cursor per subscriber",
        ],
    );
    let after_the_removal = printed_by(&stage, &["queue", "remove", "web/1", &second.to_string()]);
    let removed_again = artel(&stage, &["queue", "remove", "web/1", &second.to_string()]);
    let without_a_text = artel(&stage, &["session", "send", "web/1", " "]);

    let first_as_sent = format!("message {first}\tafter_turn\n\ttext\tKeep a cursor\n");
    let second_as_sent =
        format!("message {second}\tafter_turn\n\ttext\tForget this one\n\ttext\tand this line\n");
    let first_as_edited =
        format!("message {first}\tafter_turn\n\ttext\tKeep one cursor per subscriber\n");
    assert_eq!(sent, first_as_sent);
    assert_eq!(sent_second, second_as_sent);
    assert_eq!(listed, format!("{first_as_sent}{second_as_sent}"));
    assert_eq!(edited, format!("{first_as_edited}{second_as_sent}"));
    assert_eq!(after_the_removal, first_as_edited);
    assert_eq!(
        (removed_again.exit_code, removed_again.errors),
        (
            Some(1),
            format!("artel: arteld refused: task 1 has no unsent message {second} in its queue\n")
        )
    );
    assert_eq!(
        (without_a_text.exit_code, without_a_text.errors.as_str()),
        (
            Some(1),
            "artel: arteld refused: the text of a message is empty\n"
        )
    );
}

#[test]
fn message_for_now_and_the_mode_of_the_step_are_set_with_the_commands_of_artel() {
    let stage = stage_with_a_task(
        TaskStage::with_one_agent(arteld(), "late-event"),
        STEP_WITH_A_CHECK,
    );
    stage.events_with(1, "tool_call");

    let sent_now = printed_by(
        &stage,
        &["session", "send", "web/1", "Stop and listen", "--now"],
    );
    let events = stage.events_with_attention(1, "no_ready_signal");
    let urgent = number_of_the_message(&events, 0);
    let in_the_dialog = printed_by(&stage, &["session", "set-mode", "web/1", "dialog"]);
    let attention_in_the_dialog = printed_by(&stage, &["attention", "list"]);
    let in_auto_again = printed_by(&stage, &["session", "set-mode", "web/1", "auto"]);
    stage.events_with_attention(2, "no_ready_signal");
    let unknown_mode = artel(&stage, &["session", "set-mode", "web/1", "silent"]);

    assert_eq!(
        sent_now,
        format!("message {urgent}\tnow\n\ttext\tStop and listen\n")
    );
    assert_eq!(stage.prompt_of_turn(SCRIPTED_AGENT, 2), "Stop and listen");
    assert_eq!(in_the_dialog, "web/1\ton step implement\tAdd the cursor\n");
    assert_eq!(attention_in_the_dialog, "");
    assert_eq!(in_auto_again, in_the_dialog);
    assert_eq!(unknown_mode.exit_code, Some(2));
    assert!(
        unknown_mode.errors.contains("dialog") && unknown_mode.errors.contains("auto"),
        "the refusal names the modes: {}",
        unknown_mode.errors
    );
}

#[test]
fn gate_statistics_and_the_copies_are_shown_and_a_copy_is_removed_with_the_commands_of_artel() {
    let stage = TaskStage::with_one_agent(arteld(), "red-then-green-gate");
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    let stage = stage_with_a_task(stage, STEP_WITH_A_CHECK);
    stage.events_with_attention(1, "no_ready_signal");
    printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with_attention(2, "no_ready_signal");
    let copy_of_the_open_task = printed_by(&stage, &["worktree", "list", "web"]);
    printed_by(&stage, &["task", "signal-ready", "web/1"]);
    stage.events_with(2, "copy_script_finished");
    let copy_directory = stage.copy_directory();
    fs::write(
        copy_directory.join("fixed.txt"),
        "changed after the closing\n",
    )
    .unwrap();

    let statistics = printed_by(&stage, &["stats", "gates"]);
    let statistics_of_the_project = printed_by(&stage, &["stats", "gates", "--project", "web"]);
    let statistics_of_a_missing_project = artel(&stage, &["stats", "gates", "--project", "ghost"]);
    let copies = printed_by(&stage, &["worktree", "list", "web"]);
    let removal_without_a_confirmation = artel(&stage, &["worktree", "remove", "web/1"]);
    let removed = printed_by(
        &stage,
        &["worktree", "remove", "web/1", "--discard-changes"],
    );
    let copies_after_the_removal = printed_by(&stage, &["worktree", "list", "web"]);
    let task_after_the_removal = printed_by(&stage, &["task", "show", "web/1"]);

    assert_eq!(
        statistics,
        "scripted\trole implement\tvisits 1\tpassed on the first attempt 0\tattempts 2\t\
         turns 2\tceiling stops 0\n"
    );
    assert_eq!(statistics_of_the_project, statistics);
    assert_eq!(
        (
            statistics_of_a_missing_project.exit_code,
            statistics_of_a_missing_project.errors.as_str()
        ),
        (
            Some(1),
            "artel: arteld refused: project `ghost` is not registered\n"
        )
    );
    let directory = copy_directory.display();
    assert_eq!(
        copy_of_the_open_task,
        format!("web/1\t{directory}\tbranch task/1-add-the-cursor\tclean\ttask open\n")
    );
    let copy_of_the_closed_task = format!(
        "web/1\t{directory}\tbranch task/1-add-the-cursor\tuncommitted changes\ttask done\n"
    );
    assert_eq!(copies, copy_of_the_closed_task);
    assert_eq!(
        (
            removal_without_a_confirmation.exit_code,
            removal_without_a_confirmation.errors.as_str()
        ),
        (
            Some(1),
            "artel: arteld refused: the working copy of task web/1 holds uncommitted changes: \
             confirm that they may be discarded with the copy\n"
        )
    );
    assert_eq!(removed, format!("removed {copy_of_the_closed_task}"));
    assert!(!copy_directory.exists());
    assert_eq!(copies_after_the_removal, "");
    assert_eq!(
        lines_about_the_copy(&task_after_the_removal),
        Vec::<&str>::new()
    );
}

fn lines_about_the_copy(shown_task: &str) -> Vec<&str> {
    shown_task
        .lines()
        .filter(|line| line.starts_with("copy"))
        .collect()
}

fn stage_with_a_closed_task(project_config: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "remarks-worked-off");
    stage.write_project_config(project_config);
    let stage = stage_with_a_task(stage, STEP_WITHOUT_A_GATE);
    stage.events_with(2, "copy_script_finished");
    stage
}

fn moments_of(events: &[Event], kind_name: &str) -> Vec<Timestamp> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.occurrence.time)
        .collect()
}

fn days_after_the_closing(stage: &TaskStage, days: i64) -> Timestamp {
    moments_of(&stage.events(), "task_closed")[0]
        + SignedDuration::from_secs(days * SECONDS_IN_A_DAY)
}

fn first_sight_of_the_last_settings(stage: &TaskStage) -> Timestamp {
    let events = stage.events();
    let last_revision = &events.last().unwrap().occurrence.config_revision;
    events
        .iter()
        .find(|event| event.occurrence.config_revision == *last_revision)
        .unwrap()
        .occurrence
        .time
}

fn listed_copies(stage: &TaskStage) -> String {
    printed_by(stage, &["worktree", "list", "web"])
}

#[test]
fn list_of_the_copies_names_the_date_of_a_removal_and_what_keeps_a_copy() {
    let mut stage = stage_with_a_closed_task("");
    let repository = stage.repository();
    let copy = stage.copy_directory();
    let directory = copy.to_str().unwrap();

    let without_a_term = listed_copies(&stage);
    stage.write_project_config("[worktree]\nkeep_days = 30\n");
    let with_a_term = listed_copies(&stage);
    let date_for_the_term = days_after_the_closing(&stage, 30);
    git(
        &repository,
        &["worktree", "lock", "--reason", "still needed", directory],
    );
    let locked_before_the_date = listed_copies(&stage);
    git(&repository, &["worktree", "unlock", directory]);
    git(&copy, &["checkout", "--quiet", "--detach"]);
    let off_its_branch_before_the_date = listed_copies(&stage);
    leave_without_the_daemon_for(31 * SECONDS_IN_A_DAY, &mut stage);
    stage.events_with(1, "copy_kept");
    let off_its_branch_after_the_date = listed_copies(&stage);
    let date_after_a_month = days_after_the_closing(&stage, 30);
    stage.write_project_config("[worktree]\nkeep_days = 60\n");
    let with_a_longer_term = listed_copies(&stage);
    let date_after_two_months = days_after_the_closing(&stage, 60);

    let on_its_branch =
        format!("web/1\t{directory}\tbranch task/1-add-the-cursor\tclean\ttask done");
    let off_its_branch = format!("web/1\t{directory}\tno branch\tclean\ttask done");
    assert_eq!(without_a_term, format!("{on_its_branch}\n"));
    assert_eq!(
        with_a_term,
        format!("{on_its_branch}\tremoval {date_for_the_term}\n")
    );
    assert_eq!(
        locked_before_the_date,
        format!(
            "{on_its_branch}\tremoval {date_for_the_term}\t\
             kept: the working copy is locked with `git worktree lock`: still needed\n"
        )
    );
    assert_eq!(
        off_its_branch_before_the_date,
        format!("{off_its_branch}\tremoval {date_for_the_term}\n")
    );
    assert_eq!(
        off_its_branch_after_the_date,
        format!(
            "{off_its_branch}\tremoval {date_after_a_month}\t\
             kept: the working copy stands on no branch, its own is task/1-add-the-cursor\n"
        )
    );
    assert_eq!(
        with_a_longer_term,
        format!("{off_its_branch}\tremoval {date_after_two_months}\n")
    );
}

#[test]
fn date_of_a_removal_leaves_an_hour_after_the_term_was_written() {
    let mut stage = stage_with_a_closed_task("");
    leave_without_the_daemon_for(3 * SECONDS_IN_A_DAY, &mut stage);

    stage.write_project_config("[worktree]\nkeep_days = 1\n");
    let copies = listed_copies(&stage);

    let end_of_the_hour =
        first_sight_of_the_last_settings(&stage) + SignedDuration::from_secs(SECONDS_IN_AN_HOUR);
    assert!(end_of_the_hour > days_after_the_closing(&stage, 1));
    assert_eq!(
        copies,
        format!(
            "web/1\t{}\tbranch task/1-add-the-cursor\tclean\ttask done\t\
             removal {end_of_the_hour}\n",
            stage.copy_directory().display()
        )
    );
}

#[test]
fn failed_teardown_keeps_a_copy_and_is_named_before_the_date() {
    let stage = stage_with_a_closed_task("[worktree]\nkeep_days = 30\nteardown = [\"exit 3\"]\n");

    let copies = listed_copies(&stage);

    assert_eq!(
        copies,
        format!(
            "web/1\t{}\tbranch task/1-add-the-cursor\tclean\ttask done\tremoval {}\t\
             kept: the teardown of the working copy ended with exit code 3\n",
            stage.copy_directory().display(),
            days_after_the_closing(&stage, 30)
        )
    );
}

#[test]
fn shown_task_tells_when_its_copy_went_and_where_the_uncommitted_changes_are() {
    let mut stage = stage_with_a_closed_task("[worktree]\nkeep_days = 1\n");
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Name the cursor"],
    );
    stage.events_with(4, "copy_script_finished");
    let second_copy = stage.copy_directory().with_file_name("web-2");
    write(&second_copy.join("draft.txt"), "not committed\n");

    leave_without_the_daemon_for(2 * SECONDS_IN_A_DAY, &mut stage);
    let events = stage.events_with(2, "copy_removed");
    let first = printed_by(&stage, &["task", "show", "web/1"]);
    let second = printed_by(&stage, &["task", "show", "web/2"]);

    let removals = moments_of(&events, "copy_removed");
    assert_eq!(
        lines_about_the_copy(&first),
        [format!("copy removed\t{}\tafter 1 day", removals[0])]
    );
    assert_eq!(
        lines_about_the_copy(&second),
        [format!(
            "copy removed\t{}\tafter 1 day\tuncommitted changes in \
             refs/checkpoints/2/before-removal",
            removals[1]
        )]
    );
}
