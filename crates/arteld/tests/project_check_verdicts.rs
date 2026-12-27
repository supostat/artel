mod daemon_stage;
mod readiness_stage;
mod repository_traces;
mod task_client;
mod task_stage;

use artel_proto::{
    CheckStage, CheckedCopy, CopyProblem, FailedTest, OutputTail, PointState, ReadinessReport,
    ReasonNotChecked, RedCommand, RedCommandVerdict,
};
use readiness_stage::ReadinessStage;
use task_client::client_with_the_project;

const FIRST: CheckedCopy = CheckedCopy::First;
const SECOND: CheckedCopy = CheckedCopy::Second;

const RED_LIBTEST: &str = "test result: FAILED. 1 passed; 1 failed;";

fn command_failing_in_one_copy(copy: &str, test: &str) -> String {
    format!(
        "case $PWD in *-check-{copy}) printf 'failures:\\n    {test}\\n\\n{RED_LIBTEST}\\n'; exit 101;; esac"
    )
}

fn command_failing_with_a_test_of_the_copy() -> String {
    format!(
        "printf 'failures:\\n    always\\n    only_in_%s\\n\\n{RED_LIBTEST}\\n' ${{PWD##*-check-}}; exit 101"
    )
}

fn failed_test(name: &str, copies: &[CheckedCopy]) -> FailedTest {
    FailedTest {
        name: name.to_owned(),
        copies: copies.to_vec(),
    }
}

fn setups_of(report: &ReadinessReport) -> Vec<(CheckedCopy, CheckStage, Option<i32>)> {
    report
        .runs
        .timing
        .commands
        .iter()
        .filter(|measured| matches!(measured.stage, CheckStage::Setup | CheckStage::SetupAlone))
        .map(|measured| (measured.copy, measured.stage, measured.exit_code))
        .collect()
}

#[tokio::test]
async fn a_test_red_in_one_of_two_runs_is_named_with_its_command() {
    let stage = ReadinessStage::new();
    let unstable_command = command_failing_in_one_copy("second", "cart::adds");
    stage.describe_the_gate(&["true", &unstable_command]);
    let mut client = client_with_the_project(&stage.tasks).await;

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(runs.repeatability.state, PointState::Problem);
    assert_eq!(
        runs.repeatability.red_commands,
        [RedCommand {
            command: unstable_command,
            verdict: RedCommandVerdict::UnstableCommand { red_copy: SECOND },
            failed_tests: vec![failed_test("cart::adds", &[SECOND])],
            output_tails: Vec::new(),
        }]
    );
}

#[tokio::test]
async fn tests_that_failed_once_are_told_from_the_test_that_failed_twice() {
    let stage = ReadinessStage::new();
    let red_command = command_failing_with_a_test_of_the_copy();
    stage.describe_the_gate(&[&red_command]);
    let mut client = client_with_the_project(&stage.tasks).await;

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(
        runs.repeatability.red_commands,
        [RedCommand {
            command: red_command,
            verdict: RedCommandVerdict::UnstableTests,
            failed_tests: vec![
                failed_test("always", &[FIRST, SECOND]),
                failed_test("only_in_first", &[FIRST]),
                failed_test("only_in_second", &[SECOND]),
            ],
            output_tails: Vec::new(),
        }]
    );
}

#[tokio::test]
async fn a_command_red_twice_without_known_tests_shows_as_many_lines_as_the_config_keeps() {
    let stage = ReadinessStage::new();
    let red_command = "echo one; echo two; echo three; exit 1";
    stage.describe_the_gate(&[red_command]);
    stage
        .tasks
        .write_project_config("[gate]\noutput_tail = 2\n");
    let mut client = client_with_the_project(&stage.tasks).await;

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(runs.repeatability.state, PointState::Problem);
    assert_eq!(
        runs.repeatability.red_commands,
        [RedCommand {
            command: red_command.to_owned(),
            verdict: RedCommandVerdict::AlwaysRed,
            failed_tests: Vec::new(),
            output_tails: [FIRST, SECOND]
                .map(|copy| OutputTail {
                    copy,
                    text: "two\nthree".to_owned(),
                })
                .to_vec(),
        }]
    );
}

#[tokio::test]
async fn a_setup_that_fails_only_beside_the_first_copy_is_a_conflict_and_the_gate_still_runs_twice()
{
    let stage = ReadinessStage::new();
    let shared_directory = stage.tasks.root().join("taken-by-a-copy");
    let setup = format!("note setup; mkdir '{}'", shared_directory.display());
    stage.describe_the_gate(&["note gate"]);
    stage.tasks.write_project_config(&format!(
        "[worktree]\nsetup = [\"{setup}\"]\nteardown = [\"note teardown; rm -rf '{}'\"]\n",
        shared_directory.display()
    ));
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(
        stage.notes(),
        [
            "setup in web-check-first of web-check-first",
            "gate in web-check-first of web-check-first",
            "setup in web-check-second of web-check-first web-check-second",
            "teardown in web-check-second of web-check-first web-check-second",
            "teardown in web-check-first of web-check-first",
            "setup in web-check-second of web-check-second",
            "gate in web-check-second of web-check-second",
            "teardown in web-check-second of web-check-second",
        ]
    );
    assert_eq!(
        setups_of(&report),
        [
            (FIRST, CheckStage::Setup, Some(0)),
            (SECOND, CheckStage::Setup, Some(1)),
            (SECOND, CheckStage::SetupAlone, Some(0)),
        ]
    );
    let runs = &report.runs;
    assert_eq!(runs.isolation.state, PointState::Problem);
    assert_eq!(runs.isolation.setup_that_passes_only_alone, Some(setup));
    assert_eq!(runs.isolation.stack_name, None);
    assert_eq!(runs.copies.state, PointState::Ok);
    assert_eq!(runs.repeatability.state, PointState::Ok);
    assert_eq!(runs.timing.state, PointState::Ok);
    assert_eq!(stage.traces(), traces_before);
    assert!(stage.copies_on_the_disk().is_empty());
}

#[tokio::test]
async fn a_setup_that_fails_even_alone_is_not_repeatable_and_leaves_the_gate_of_the_first_copy() {
    let stage = ReadinessStage::new();
    let setup = "case $PWD in *-check-second) exit 4;; esac";
    stage.describe_the_gate(&["note gate"]);
    stage.tasks.write_project_config(&format!(
        "[worktree]\nsetup = [\"{setup}\"]\nteardown = [\"note teardown\"]\n"
    ));
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(
        stage.notes(),
        [
            "gate in web-check-first of web-check-first",
            "teardown in web-check-second of web-check-first web-check-second",
            "teardown in web-check-first of web-check-first",
            "teardown in web-check-second of web-check-second",
        ]
    );
    assert_eq!(
        setups_of(&report),
        [
            (FIRST, CheckStage::Setup, Some(0)),
            (SECOND, CheckStage::Setup, Some(4)),
            (SECOND, CheckStage::SetupAlone, Some(4)),
        ]
    );
    let runs = &report.runs;
    let setup_failed = PointState::NotChecked {
        reason: ReasonNotChecked::SetupFailed,
    };
    assert_eq!(runs.copies.state, PointState::Problem);
    assert_eq!(
        runs.copies.problems,
        [CopyProblem::SetupNotRepeatable {
            command: setup.to_owned(),
        }]
    );
    assert_eq!(runs.isolation.state, setup_failed);
    assert_eq!(runs.isolation.setup_that_passes_only_alone, None);
    assert_eq!(runs.repeatability.state, setup_failed);
    assert_eq!(runs.timing.state, PointState::Ok);
    assert_eq!(stage.traces(), traces_before);
    assert!(stage.copies_on_the_disk().is_empty());
}

#[tokio::test]
async fn an_installation_of_the_draft_that_fails_only_beside_the_first_copy_is_a_problem_too() {
    let stage = ReadinessStage::new();
    stage
        .tasks
        .commit_into_repository("package.json", "{\"scripts\": {\"test\": \"vitest\"}}\n");
    stage
        .tasks
        .commit_into_repository("package-lock.json", "{}\n");
    stage.write_program(
        "npm",
        "case $1:$PWD in ci:*-check-second) [ ! -e ../web-check-first ];; esac",
    );
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(report.runs.isolation.state, PointState::Problem);
    assert_eq!(
        report.runs.isolation.setup_that_passes_only_alone,
        Some("npm ci".to_owned())
    );
    assert!(
        report.draft.contains("\nsetup = [\"npm ci\"]\n"),
        "{}",
        report.draft
    );
}

#[tokio::test]
async fn the_draft_turns_on_what_the_runs_have_proven_and_explains_the_rest() {
    let stage = ReadinessStage::new();
    stage.tasks.commit_into_repository(
        "Cargo.toml",
        "[workspace]\nmembers = []\nresolver = \"3\"\n",
    );
    stage.write_program(
        "cargo",
        "note \"cargo $*\"\ncase $* in *--list) echo 'tests::adds: test'; echo 'tests::sums: test'; echo; echo '2 tests, 0 benchmarks';; clippy*) exit 101;; esac",
    );
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    let commands: Vec<(CheckedCopy, CheckStage, &str)> = report
        .runs
        .timing
        .commands
        .iter()
        .map(|measured| (measured.copy, measured.stage, measured.command.as_str()))
        .collect();
    let count = "cargo test --workspace -- --list | grep -c ': test$'";
    assert_eq!(
        commands,
        [
            (FIRST, CheckStage::Gate, "cargo build --workspace"),
            (FIRST, CheckStage::Gate, "cargo test --workspace"),
            (
                FIRST,
                CheckStage::Gate,
                "cargo clippy --workspace --all-targets"
            ),
            (FIRST, CheckStage::QuickCheck, "cargo fmt --all --check"),
            (FIRST, CheckStage::TestCount, count),
            (SECOND, CheckStage::Gate, "cargo build --workspace"),
            (SECOND, CheckStage::Gate, "cargo test --workspace"),
            (
                SECOND,
                CheckStage::Gate,
                "cargo clippy --workspace --all-targets"
            ),
        ]
    );
    assert_eq!(report.runs.timing.commands[4].tests, Some(2));
    for expected in [
        "\nquick = [\"cargo fmt --all --check\"]\n",
        "\ncount = \"cargo test --workspace -- --list | grep -c ': test$'\"\n",
        "\n# Keep in mind, `cargo clippy --workspace --all-targets` failed in both copies.\n",
    ] {
        assert!(report.draft.contains(expected), "{}", report.draft);
    }
}

#[tokio::test]
async fn the_quick_check_and_the_count_of_the_human_are_not_replaced_by_the_found_ones() {
    let stage = ReadinessStage::new();
    stage.tasks.commit_into_repository(
        "Cargo.toml",
        "[workspace]\nmembers = []\nresolver = \"3\"\n",
    );
    stage.write_program("cargo", "note \"cargo $*\"");
    let config = "[gate]\nquick = [\"note own quick\"]\ncount = \"echo 7\"\n";
    stage.tasks.write_project_config(config);
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    let commands: Vec<String> = stage
        .started_commands()
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert_eq!(commands.len(), 7, "{commands:#?}");
    assert_eq!(commands[3], "echo 7");
    assert!(report.draft.starts_with(config), "{}", report.draft);
    assert_eq!(report.draft.matches("quick = ").count(), 1);
    assert_eq!(report.draft.matches("count = ").count(), 1);
}
