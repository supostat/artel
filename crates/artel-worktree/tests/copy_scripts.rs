mod demo_repository;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsString;
use std::io;
use std::process::{Child, Command};

use artel_worktree::{ScriptWatch, TaskCopy};
use demo_repository::{DemoRepository, NeverStopped, environment_with_the_path, read, settings_of};

const TASK: u64 = 7;
const TITLE: &str = "Fix login";
const VARIABLE_OF_THE_TEST_PROCESS: &str = "CARGO_MANIFEST_DIR";
const VARIABLES_OF_THE_SHELL_ITSELF: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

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
        .run_script(
            &commands(&["pwd", "echo first > order.log", "echo second >> order.log"]),
            &environment_with_the_path(),
            &NeverStopped,
        )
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
        .run_script(
            &commands(&[
                "echo before",
                "echo broken >&2; exit 3",
                "echo after > never.log",
            ]),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), Some(3));
    assert_eq!(
        outcome.output(),
        "$ echo before\nbefore\n$ echo broken >&2; exit 3\nbroken\n"
    );
    assert_eq!(
        outcome.last_command_and_its_output(),
        "$ echo broken >&2; exit 3\nbroken\n"
    );
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn output_keeps_the_order_of_both_streams() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);
    let command = "echo to output; echo to errors >&2; echo to output again";

    let outcome = copy
        .run_script(
            &commands(&[command]),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();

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
        .run_script(
            &commands(&["printf unfinished", "echo next"]),
            &environment_with_the_path(),
            &NeverStopped,
        )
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
        .run_script(
            &commands(&["kill -KILL $$", "echo after > never.log"]),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), None);
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn script_without_commands_succeeds_with_no_output() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(&[], &environment_with_the_path(), &NeverStopped)
        .unwrap();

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

    let setup = copy
        .run_script(
            settings.setup(),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();
    let stack_after_setup = read(&copy.directory().join("stack.log"));
    let teardown = copy
        .run_script(
            settings.teardown(),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();

    assert!(setup.succeeded());
    assert_eq!(stack_after_setup, "started\n");
    assert_eq!(
        teardown.output(),
        "$ cat stack.log\nstarted\n$ rm stack.log\n"
    );
    assert!(!copy.directory().join("stack.log").exists());
}

#[test]
fn script_gets_only_the_environment_it_is_given() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);
    let environment = BTreeMap::from([
        ("PATH".to_owned(), env::var_os("PATH").unwrap()),
        ("DATABASE_URL".to_owned(), OsString::from("db of the copy")),
        ("EMPTY".to_owned(), OsString::new()),
    ]);
    assert!(env::var_os(VARIABLE_OF_THE_TEST_PROCESS).is_some());

    let outcome = copy
        .run_script(
            &commands(&["env > environment.log", "echo \"$DATABASE_URL\""]),
            &environment,
            &NeverStopped,
        )
        .unwrap();

    assert_eq!(
        outcome.output(),
        "$ env > environment.log\n$ echo \"$DATABASE_URL\"\ndb of the copy\n"
    );
    let environment_of_the_script = read(&copy.directory().join("environment.log"));
    let names: BTreeSet<&str> = environment_of_the_script
        .lines()
        .filter_map(|line| Some(line.split_once('=')?.0))
        .filter(|name| !VARIABLES_OF_THE_SHELL_ITSELF.contains(name))
        .collect();
    assert_eq!(names, BTreeSet::from(["DATABASE_URL", "EMPTY", "PATH"]));
}

#[derive(Default)]
struct StoppedAfterTheFirstCommand {
    a_command_ended: Cell<bool>,
    by_the_time_limit: bool,
}

impl ScriptWatch for StoppedAfterTheFirstCommand {
    fn stop_is_requested(&self) -> bool {
        self.a_command_ended.get() && !self.by_the_time_limit
    }

    fn time_is_up(&self) -> bool {
        self.a_command_ended.get() && self.by_the_time_limit
    }

    fn start_command(&self, mut command: Command) -> io::Result<Child> {
        command.spawn()
    }

    fn command_ended(&self) {
        self.a_command_ended.set(true);
    }
}

#[derive(Default)]
struct WithTheStartedCommands {
    started_commands: RefCell<Vec<u32>>,
}

impl ScriptWatch for WithTheStartedCommands {
    fn stop_is_requested(&self) -> bool {
        false
    }

    fn time_is_up(&self) -> bool {
        false
    }

    fn start_command(&self, mut command: Command) -> io::Result<Child> {
        let running_command = command.spawn()?;
        self.started_commands
            .borrow_mut()
            .push(running_command.id());
        Ok(running_command)
    }

    fn command_ended(&self) {}
}

fn signal(arguments: &[&str]) -> bool {
    Command::new("kill")
        .args(arguments)
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn script_goes_on_while_a_process_it_left_in_the_background_still_runs() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(
            &commands(&[
                "sleep 600 & echo $! > server.pid; echo started",
                "echo next",
            ]),
            &environment_with_the_path(),
            &NeverStopped,
        )
        .unwrap();

    let server = read(&copy.directory().join("server.pid"));
    let server_still_runs = signal(&["-0", server.trim()]);
    signal(&["-KILL", server.trim()]);
    assert!(server_still_runs);
    assert!(outcome.succeeded());
    assert_eq!(
        outcome.output(),
        "$ sleep 600 & echo $! > server.pid; echo started\nstarted\n$ echo next\nnext\n"
    );
}

#[test]
fn script_stopped_between_commands_does_not_start_the_next_one() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(
            &commands(&["echo first", "echo after > never.log"]),
            &environment_with_the_path(),
            &StoppedAfterTheFirstCommand::default(),
        )
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), None);
    assert!(!outcome.timed_out());
    assert_eq!(outcome.output(), "$ echo first\nfirst\n");
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn script_whose_time_is_up_does_not_start_the_next_command_and_says_why() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);

    let outcome = copy
        .run_script(
            &commands(&["echo first", "echo after > never.log"]),
            &environment_with_the_path(),
            &StoppedAfterTheFirstCommand {
                by_the_time_limit: true,
                ..StoppedAfterTheFirstCommand::default()
            },
        )
        .unwrap();

    assert!(!outcome.succeeded());
    assert_eq!(outcome.exit_code(), None);
    assert!(outcome.timed_out());
    assert_eq!(outcome.output(), "$ echo first\nfirst\n");
    assert!(!copy.directory().join("never.log").exists());
}

#[test]
fn every_command_of_the_script_is_started_by_the_watch() {
    let repository = DemoRepository::new();
    let copy = copy_in(&repository);
    let watch = WithTheStartedCommands::default();

    copy.run_script(
        &commands(&["echo $$ > shells.log", "echo $$ >> shells.log"]),
        &environment_with_the_path(),
        &watch,
    )
    .unwrap();

    let shells: Vec<u32> = read(&copy.directory().join("shells.log"))
        .lines()
        .map(|shell| shell.parse().unwrap())
        .collect();
    assert_eq!(shells.len(), 2);
    assert_eq!(shells, *watch.started_commands.borrow());
}
