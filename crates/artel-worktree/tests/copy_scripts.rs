mod demo_repository;

use artel_worktree::TaskCopy;
use demo_repository::{DemoRepository, read, settings_of};

const TASK: u64 = 7;
const TITLE: &str = "Fix login";

fn commands(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn copy_in(repository: &DemoRepository) -> TaskCopy {
    repository.copies("").create(TASK, TITLE).unwrap()
}

#[test]
fn commands_run_in_order_in_the_directory_of_the_copy() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(&commands(&[
            "pwd",
            "echo first > order.log",
            "echo second >> order.log",
        ]))
        .unwrap();

    assert!(outcome.succeeded());
    assert_eq!(outcome.exit_code(), Some(0));
    assert_eq!(
        outcome.output(),
        format!(
            "$ pwd\n{}\n$ echo first > order.log\n$ echo second >> order.log\n",
            copy.directory().display()
        )
    );
    assert_eq!(read(&copy.directory().join("order.log")), "first\nsecond\n");
}

#[test]
fn failed_command_returns_its_output_and_code_and_the_next_one_does_not_run() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(&commands(&[
            "echo before",
            "echo broken >&2; exit 3",
            "echo after > never.log",
        ]))
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), Some(3));
    assert_eq!(
        outcome.output(),
        "$ echo before\nbefore\n$ echo broken >&2; exit 3\nbroken\n"
    );
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn output_keeps_the_order_of_both_streams() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);
    let command = "echo to output; echo to errors >&2; echo to output again";

    let outcome = copy.run_script(&commands(&[command])).unwrap();

    assert_eq!(
        outcome.output(),
        format!("$ {command}\nto output\nto errors\nto output again\n")
    );
}

#[test]
fn output_without_a_final_newline_does_not_run_into_the_next_command() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(&commands(&["printf unfinished", "echo next"]))
        .unwrap();

    assert_eq!(
        outcome.output(),
        "$ printf unfinished\nunfinished\n$ echo next\nnext\n"
    );
}

#[test]
fn command_ended_by_a_signal_fails_without_an_exit_code() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(&commands(&["kill -KILL $$", "echo after > never.log"]))
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), None);
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn script_without_commands_succeeds_with_no_output() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy.run_script(&[]).unwrap();

    assert!(outcome.succeeded());
    assert_eq!(outcome.output(), "");
}

#[test]
fn setup_and_teardown_of_the_settings_run_as_scripts_of_the_copy() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);
    let settings = settings_of(
        "setup = [\"echo started > stack.log\"]\nteardown = [\"cat stack.log\", \"rm stack.log\"]",
    );

    let setup = copy.run_script(settings.setup()).unwrap();
    let stack_after_setup = read(&copy.directory().join("stack.log"));
    let teardown = copy.run_script(settings.teardown()).unwrap();

    assert!(setup.succeeded());
    assert_eq!(stack_after_setup, "started\n");
    assert_eq!(
        teardown.output(),
        "$ cat stack.log\nstarted\n$ rm stack.log\n"
    );
    assert!(!copy.directory().join("stack.log").exists());
}
