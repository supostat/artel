#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use artel_fake_agent::workspace_binary;
use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use daemon_stage::{DaemonStage, LONGEST_WAIT};

struct Printed {
    succeeded: bool,
    exit_code: Option<i32>,
    output: String,
    errors: String,
}

struct FollowedFeed {
    process: Child,
    printed_lines: Receiver<String>,
}

impl FollowedFeed {
    fn next_line(&self) -> String {
        self.printed_lines
            .recv_timeout(LONGEST_WAIT)
            .expect("artel feed --follow printed nothing in time")
    }
}

impl Drop for FollowedFeed {
    fn drop(&mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }
}

fn arteld() -> &'static Path {
    static ARTELD: OnceLock<PathBuf> = OnceLock::new();
    ARTELD.get_or_init(|| workspace_binary("arteld", "arteld").unwrap())
}

fn stage() -> DaemonStage {
    DaemonStage::new(arteld())
}

fn artel_command(stage: &DaemonStage, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_artel"));
    command
        .arg("--config-dir")
        .arg(stage.config_directory())
        .args(arguments)
        .env("HOME", stage.home_directory())
        .env_remove(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)
        .current_dir(stage.root())
        .stdin(Stdio::null());
    command
}

fn artel(stage: &DaemonStage, arguments: &[&str]) -> Printed {
    let Output {
        status,
        stdout,
        stderr,
    } = artel_command(stage, arguments).output().unwrap();
    Printed {
        succeeded: status.success(),
        exit_code: status.code(),
        output: String::from_utf8(stdout).unwrap(),
        errors: String::from_utf8(stderr).unwrap(),
    }
}

fn printed_by(stage: &DaemonStage, arguments: &[&str]) -> String {
    let printed = artel(stage, arguments);
    assert!(
        printed.succeeded,
        "artel {arguments:?} failed: {}",
        printed.errors
    );
    assert_eq!(printed.errors, "");
    printed.output
}

fn follow_the_feed(stage: &DaemonStage) -> FollowedFeed {
    let mut process = artel_command(stage, &["feed", "--follow"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let output = BufReader::new(process.stdout.take().unwrap());
    let (to_the_test, printed_lines) = mpsc::channel();
    thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            if to_the_test.send(line).is_err() {
                return;
            }
        }
    });
    FollowedFeed {
        process,
        printed_lines,
    }
}

fn change_the_settings(stage: &DaemonStage, contents_of_the_template: &str) {
    stage.write_into_data_directory("workflows/default.toml", contents_of_the_template);
    printed_by(stage, &["project", "list"]);
}

fn starts_of(feed_lines: &str) -> Vec<String> {
    feed_lines
        .lines()
        .map(|line| {
            let mut words = line.split(' ');
            let place = words.next().unwrap();
            let _time = words.next().unwrap();
            let kind = words.next().unwrap();
            format!("{place} {kind}")
        })
        .collect()
}

#[test]
fn a_project_registered_by_artel_survives_a_restart_of_the_daemon() {
    let stage = stage();
    let daemon = stage.start_daemon();
    let repository = stage.repository("demo-repository");
    let expected_list = format!("demo\t{}\n", repository.display());

    let registered = printed_by(
        &stage,
        &["project", "add", "demo", "demo-repository", "--no-check"],
    );
    let listed = printed_by(&stage, &["project", "list"]);
    daemon.stop();
    let _restarted_daemon = stage.start_daemon();
    let listed_after_the_restart = printed_by(&stage, &["project", "list"]);

    assert_eq!(
        registered,
        format!("registered demo at {}\n", repository.display())
    );
    assert_eq!(listed, expected_list);
    assert_eq!(listed_after_the_restart, expected_list);
}

#[test]
fn the_feed_prints_the_events_of_the_journals_one_per_line() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    let repository = stage.repository("demo-repository");
    stage.repository("other-repository");
    let revision_at_the_start = stage.data_revision();
    printed_by(
        &stage,
        &["project", "add", "demo", "demo-repository", "--no-check"],
    );
    printed_by(
        &stage,
        &["project", "add", "other", "other-repository", "--no-check"],
    );
    change_the_settings(&stage, "first");

    let whole_feed = printed_by(&stage, &["feed"]);
    let feed_of_demo = printed_by(&stage, &["feed", "--project", "demo"]);
    let feed_after_the_second_event =
        printed_by(&stage, &["feed", "--project", "demo", "--after", "2"]);
    let feed_after_the_last_event =
        printed_by(&stage, &["feed", "--project", "demo", "--after", "4"]);

    assert_eq!(
        starts_of(&whole_feed),
        [
            "demo/1 project_registered",
            "demo/2 settings_changed",
            "demo/3 settings_changed",
            "demo/4 settings_changed",
            "other/1 project_registered",
            "other/2 settings_changed",
            "other/3 settings_changed",
        ]
    );
    assert_eq!(
        starts_of(&feed_of_demo),
        [
            "demo/1 project_registered",
            "demo/2 settings_changed",
            "demo/3 settings_changed",
            "demo/4 settings_changed",
        ]
    );
    assert_eq!(
        starts_of(&feed_after_the_second_event),
        ["demo/3 settings_changed", "demo/4 settings_changed"]
    );
    assert_eq!(feed_after_the_last_event, "");
    let first_line = feed_of_demo.lines().next().unwrap();
    let first_event = &stage.events_of("demo")[0];
    assert!(
        first_line.starts_with(&format!(
            "demo/1 {} project_registered ",
            first_event.occurrence.time
        )),
        "{first_line}"
    );
    assert!(
        first_line.contains(&format!("path={:?}", repository.to_str().unwrap())),
        "{first_line}"
    );
    assert!(
        first_line.contains(&format!("config_rev={revision_at_the_start:?}")),
        "{first_line}"
    );
}

#[test]
fn the_followed_feed_keeps_printing_events_as_they_are_written() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    stage.repository("demo-repository");
    printed_by(
        &stage,
        &["project", "add", "demo", "demo-repository", "--no-check"],
    );

    let followed_feed = follow_the_feed(&stage);
    let lines_of_the_journal = [followed_feed.next_line(), followed_feed.next_line()];
    change_the_settings(&stage, "first");
    let line_of_the_new_event = followed_feed.next_line();

    assert_eq!(
        starts_of(&lines_of_the_journal.join("\n")),
        ["demo/1 project_registered", "demo/2 settings_changed"]
    );
    assert_eq!(
        starts_of(&line_of_the_new_event),
        ["demo/3 settings_changed"]
    );
}

#[test]
fn the_cursor_of_the_feed_needs_its_project() {
    let stage = stage();

    let printed = artel(&stage, &["feed", "--after", "2"]);

    assert!(!printed.succeeded);
    assert!(printed.errors.contains("--project"), "{}", printed.errors);
}

#[test]
fn a_refusal_of_the_daemon_is_printed_and_ends_artel_with_a_failure() {
    let stage = stage();
    let _daemon = stage.start_daemon();
    std::fs::create_dir_all(stage.root().join("plain-directory")).unwrap();

    let not_a_repository = artel(&stage, &["project", "add", "plain", "plain-directory"]);
    let missing_directory = artel(&stage, &["project", "add", "missing", "missing-directory"]);
    let unknown_project = artel(&stage, &["feed", "--project", "ghost"]);

    assert_eq!(not_a_repository.exit_code, Some(1));
    assert_eq!(not_a_repository.output, "");
    assert_eq!(
        not_a_repository.errors,
        format!(
            "artel: arteld refused: {} is not the working tree of a git repository\n",
            stage.root().join("plain-directory").display()
        )
    );
    assert_eq!(missing_directory.exit_code, Some(1));
    assert!(
        missing_directory
            .errors
            .starts_with("artel: project path missing-directory: "),
        "{}",
        missing_directory.errors
    );
    assert_eq!(unknown_project.exit_code, Some(1));
    assert_eq!(
        unknown_project.errors,
        "artel: arteld refused: project `ghost` is not registered\n"
    );
    assert_eq!(printed_by(&stage, &["project", "list"]), "");
}

#[test]
fn without_a_daemon_artel_says_that_arteld_is_not_running() {
    let stage = stage();

    let before_the_first_start = artel(&stage, &["project", "list"]);
    stage.start_daemon().stop();
    let after_the_daemon_stopped = artel(&stage, &["agent", "list"]);

    for printed in [before_the_first_start, after_the_daemon_stopped] {
        assert_eq!(printed.exit_code, Some(1));
        assert_eq!(printed.output, "");
        assert_eq!(
            printed.errors,
            format!(
                "artel: arteld is not running: nothing listens on {}\n",
                stage.operator_socket().display()
            )
        );
    }
}

#[test]
fn agents_are_listed_with_their_reach_and_unknown_capabilities() {
    let stage = stage();
    stage.write_shared_config(
        "\n[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\", \"--stdio\"]\nmodel = \"opus\"\n\n[agents.local-small]\nkind = \"model\"\nendpoint = \"http://localhost:11434\"\n",
    );
    let _daemon = stage.start_daemon();

    let listed = printed_by(&stage, &["agent", "list"]);

    assert_eq!(
        listed,
        "claude\tacp\tclaude-acp --stdio\tmodel=opus\tcapabilities not known yet\n\
         local-small\tmodel\thttp://localhost:11434\tcapabilities not known yet\n"
    );
}
