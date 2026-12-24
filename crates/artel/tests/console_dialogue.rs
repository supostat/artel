#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use artel_fake_agent::workspace_binary;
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
"#;

const CHECK_SCRIPT: &str = r#"for part in 1 2 3 4 5; do echo "checked part $part"; done
if test -f fixed.txt; then
    echo "all parts hold"
else
    echo "fixed.txt is missing" >&2
    exit 7
fi
"#;

struct Printed {
    exit_code: Option<i32>,
    output: String,
    errors: String,
}

fn arteld() -> &'static Path {
    static ARTELD: OnceLock<PathBuf> = OnceLock::new();
    ARTELD.get_or_init(|| workspace_binary("arteld", "arteld").unwrap())
}

fn stage_with_a_task(stage: TaskStage, steps: &str) -> TaskStage {
    stage.write_workflow("feature", steps);
    printed_by(&stage, &["project", "add", "web", "web-repository"]);
    printed_by(
        &stage,
        &["task", "create", "web", "feature", "Add the cursor"],
    );
    stage
}

fn artel(stage: &TaskStage, arguments: &[&str]) -> Printed {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_artel"))
        .arg("--config-dir")
        .arg(stage.stage.config_directory())
        .args(arguments)
        .env("HOME", stage.stage.home_directory())
        .current_dir(stage.root())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    Printed {
        exit_code: status.code(),
        output: String::from_utf8(stdout).unwrap(),
        errors: String::from_utf8(stderr).unwrap(),
    }
}

fn printed_by(stage: &TaskStage, arguments: &[&str]) -> String {
    let printed = artel(stage, arguments);
    assert_eq!(
        (printed.exit_code, printed.errors.as_str()),
        (Some(0), ""),
        "artel {arguments:?} failed"
    );
    printed.output
}

fn number_of_the_message(events: &[artel_proto::Event], position: usize) -> u64 {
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
        format!(
            "web/1\t{directory}\tbranch task/1-add-the-cursor\tuncommitted changes\ttask open\n"
        )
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
}
