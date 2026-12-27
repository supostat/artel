#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/held_repository/mod.rs"]
mod held_repository;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};

use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use daemon_stage::{git, write};
use held_repository::HeldRepository;
use task_console::{artel, arteld, printed_by};
use task_stage::{TaskStage, names_of, wait_until};

const SECRET_VALUE: &str = "correct-horse-battery-staple";

const REGISTER_WITHOUT_THE_CHECK: [&str; 5] =
    ["project", "add", "web", "web-repository", "--no-check"];
const CHECK: [&str; 3] = ["project", "check", "web"];
const LAST_REPORT: [&str; 4] = ["project", "check", "web", "--last"];
const DRAFT: [&str; 4] = ["project", "check", "web", "--draft"];

const MAKEFILE: &str = "build:\n\tcc main.c\n\ntest:\n\t./run-tests\n\nlint:\n\t./run-linter\n";

const POINTS_OF_THE_PREPARED_REPOSITORY: &str = "\
\tremark\tthe check does not see uncommitted files: 1
commands\tok
\tgate\tmake build\tbuild\tfrom the makefile
\tgate\tmake test\ttest\tfrom the makefile
\tgate\tmake lint\tlinter\tfrom the makefile
\tquick check\tmake lint
files outside git\tok
\tneeded\t.env\tits sample .env.example is in git
\tremark\t.env does not reach a working copy: add it to `copy` or `share` of [worktree] in config.toml
\tother\tnotes.txt
\tremark\t.env looks like a secret
instructions\tok
\tfile\tCLAUDE.md
\tremark\tCLAUDE.md names `npm test`, neither the gate nor the quick check runs it
";

const POINTS_WITHOUT_RUNS: &str = "\
timing\tnot checked\tthe check made no working copies
repeatability\tnot checked\tthe check made no working copies
isolation\tnot checked\tconfig.toml has no `setup`, so the stack of the project is not described
";

const POINTS_OF_THE_EMPTY_REPOSITORY: &str = "\
commands\tproblem
\tproblem\tno test command is found
\tremark\tno linter command is found
files outside git\tok
instructions\tok
\tremark\tthe repository has no instructions for agents
";

fn stage() -> TaskStage {
    TaskStage::with_one_agent(arteld(), "hold")
}

fn stage_with_a_prepared_repository() -> TaskStage {
    let stage = stage();
    let repository = stage.repository();
    stage.commit_into_repository(".gitignore", ".env\n");
    stage.commit_into_repository(".env.example", "TOKEN=\n");
    stage.commit_into_repository("Makefile", MAKEFILE);
    stage.commit_into_repository("CLAUDE.md", "Run `make test`, never `npm test`.\n");
    write(&repository.join(".env"), &format!("TOKEN={SECRET_VALUE}\n"));
    write(&repository.join("notes.txt"), "ideas\n");
    stage
}

fn checking_console(stage: &TaskStage) -> Child {
    Command::new(env!("CARGO_BIN_EXE_artel"))
        .arg("--config-dir")
        .arg(stage.stage.config_directory())
        .args(CHECK)
        .env("HOME", stage.stage.home_directory())
        .env_remove(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

fn commit_line(stage: &TaskStage) -> String {
    format!(
        "commit\t{}\n",
        git(&stage.repository(), &["rev-parse", "HEAD"])
    )
}

fn readiness_events(stage: &TaskStage) -> Vec<String> {
    names_of(&stage.events())
        .into_iter()
        .filter(|name| name.starts_with("readiness_"))
        .collect()
}

#[test]
fn a_repository_without_problems_gets_its_report_and_the_code_zero() {
    let stage = stage_with_a_prepared_repository();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let report = printed_by(&stage, &CHECK);
    let last_report = printed_by(&stage, &LAST_REPORT);

    let points = format!(
        "{}{POINTS_OF_THE_PREPARED_REPOSITORY}{POINTS_WITHOUT_RUNS}",
        commit_line(&stage)
    );
    assert_eq!(
        report,
        format!("checking web\n{points}draft of config.toml: artel project check web --draft\n")
    );
    let (time_of_the_report, last_points) = last_report.split_once('\n').unwrap();
    assert!(
        time_of_the_report.starts_with("checked web at 20"),
        "{time_of_the_report}"
    );
    assert_eq!(last_points, points);
    assert_eq!(
        readiness_events(&stage),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_finished"
        ]
    );
    assert!(!report.contains(SECRET_VALUE));
}

#[test]
fn a_problem_gives_the_code_three_to_the_check_and_to_its_last_report() {
    let stage = stage();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let check = artel(&stage, &CHECK);
    let last_report = artel(&stage, &LAST_REPORT);
    let draft = artel(&stage, &DRAFT);

    for printed in [&check, &last_report] {
        assert_eq!(printed.exit_code, Some(3), "{}", printed.errors);
        assert_eq!(printed.errors, "");
        assert!(
            printed.output.contains(POINTS_OF_THE_EMPTY_REPOSITORY),
            "{}",
            printed.output
        );
    }
    assert_eq!(draft.exit_code, Some(0));
}

#[test]
fn the_draft_is_printed_as_it_is_so_that_it_can_become_the_config() {
    let stage = stage_with_a_prepared_repository();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    printed_by(&stage, &CHECK);

    let draft = printed_by(&stage, &DRAFT);
    stage.write_project_config(&draft);
    let check_with_the_draft_as_the_config = printed_by(&stage, &CHECK);
    let draft_from_the_draft = printed_by(&stage, &DRAFT);

    assert_eq!(
        draft,
        "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.

[worktree]
# Proposed by `artel project check`:
# copy = [\".env\"]

[gate]
# Proposed by `artel project check`:
# quick = [\"make lint\"]

# The gate belongs to a step of a workflow template and not to this file:
# gate = [\"make build\", \"make test\", \"make lint\"]

# Files that look like secrets, Artel does not read this section yet:
# [safety]
# secret = [\".env\"]
"
    );
    assert!(check_with_the_draft_as_the_config.contains("commands\tok\n"));
    assert_eq!(draft_from_the_draft, draft);
    assert!(!draft.contains(SECRET_VALUE));
}

#[test]
fn without_a_report_the_code_is_one_and_the_reason_is_named() {
    let stage = stage();
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);

    let last_report = artel(&stage, &LAST_REPORT);
    let draft = artel(&stage, &DRAFT);
    let unknown_project = artel(&stage, &["project", "check", "ghost"]);
    stage.write_project_config("[worktree]\nbase = \"no-such-branch\"\n");
    let failed_check = artel(&stage, &CHECK);

    for printed in [last_report, draft] {
        assert_eq!(printed.exit_code, Some(1));
        assert_eq!(printed.output, "");
        assert_eq!(
            printed.errors,
            "artel: arteld refused: project `web` has no readiness report yet: run `artel project check web`\n"
        );
    }
    assert_eq!(unknown_project.exit_code, Some(1));
    assert_eq!(
        unknown_project.errors,
        "artel: arteld refused: project `ghost` is not registered\n"
    );
    assert_eq!(failed_check.exit_code, Some(1));
    assert_eq!(failed_check.output, "checking web\n");
    assert!(
        failed_check
            .errors
            .starts_with("artel: the readiness check of `web` gave no report: ")
            && failed_check.errors.contains("no-such-branch"),
        "{}",
        failed_check.errors
    );
}

#[test]
fn the_last_report_and_the_draft_are_not_asked_for_together() {
    let stage = stage();

    let printed = artel(&stage, &["project", "check", "web", "--last", "--draft"]);

    assert_eq!(printed.exit_code, Some(2));
    assert!(
        printed.errors.contains("--last") && printed.errors.contains("--draft"),
        "{}",
        printed.errors
    );
}

#[test]
fn a_registration_shows_the_quick_points_and_succeeds_even_with_a_problem() {
    let stage = stage();

    let registered = printed_by(&stage, &["project", "add", "web", "web-repository"]);

    assert_eq!(
        registered,
        format!(
            "registered web at {}\n{}{POINTS_OF_THE_EMPTY_REPOSITORY}\
             the check goes on in arteld, its report: artel project check web --last\n",
            stage.repository().display(),
            commit_line(&stage)
        )
    );
    wait_until("the end of the check", || {
        readiness_events(&stage).contains(&"readiness_finished".to_owned())
    });
    assert_eq!(artel(&stage, &LAST_REPORT).exit_code, Some(3));
}

#[test]
fn a_registration_without_the_check_writes_no_event_of_it() {
    let stage = stage();

    let registered = printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    printed_by(&stage, &["project", "list"]);

    assert_eq!(
        registered,
        format!("registered web at {}\n", stage.repository().display())
    );
    assert_eq!(
        names_of(&stage.events()),
        ["project_registered", "settings_changed"]
    );
}

#[test]
fn a_refused_check_does_not_undo_the_registration() {
    let stage = stage();
    stage.write_project_config("[worktree]\nsetup = \"npm ci\"\n");

    let registered = artel(&stage, &["project", "add", "web", "web-repository"]);
    let listed = printed_by(&stage, &["project", "list"]);

    assert_eq!(registered.exit_code, Some(0));
    assert_eq!(
        registered.output,
        format!("registered web at {}\n", stage.repository().display())
    );
    assert!(
        registered.errors.starts_with(
            "artel: the project is registered, but its readiness is not known: arteld refused: "
        ) && registered.errors.contains("setup"),
        "{}",
        registered.errors
    );
    assert_eq!(listed, format!("web\t{}\n", stage.repository().display()));
}

#[test]
fn an_interrupted_console_ends_only_its_own_output_and_the_next_one_joins_the_check() {
    let stage = stage();
    let held = HeldRepository::of(&stage);
    printed_by(&stage, &REGISTER_WITHOUT_THE_CHECK);
    let mut interrupted_console = checking_console(&stage);
    held.wait_until_reached();
    let interrupted = Command::new("kill")
        .args(["-INT", &interrupted_console.id().to_string()])
        .status()
        .unwrap();
    assert!(interrupted.success());
    let status_of_the_interrupted_console = interrupted_console.wait().unwrap();

    let mut joined_console = checking_console(&stage);
    let mut printed_lines = BufReader::new(joined_console.stdout.take().unwrap()).lines();
    let first_line = printed_lines.next().unwrap().unwrap();
    held.release();
    let last_line = printed_lines.last().unwrap().unwrap();
    let status_of_the_joined_console = joined_console.wait().unwrap();

    assert_eq!(status_of_the_interrupted_console.code(), None);
    assert_eq!(first_line, "joined the check of web that already runs");
    assert_eq!(
        last_line,
        "draft of config.toml: artel project check web --draft"
    );
    assert_eq!(status_of_the_joined_console.code(), Some(3));
    assert_eq!(
        readiness_events(&stage),
        [
            "readiness_started",
            "readiness_points_found",
            "readiness_finished"
        ]
    );
}
