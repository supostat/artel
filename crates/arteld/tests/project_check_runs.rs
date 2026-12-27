mod daemon_stage;
mod readiness_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    CheckStage, CheckedCopy, CopyProblem, EventKind, FixedStackName, MeasuredCommand, PointState,
    ReadinessReport, ReasonNotChecked, RunLimits, StackNamePlace,
};
use daemon_stage::{git, write};
use readiness_stage::ReadinessStage;
use task_client::client_with_the_project;
use task_stage::{events_named, names_of};

const FIRST: CheckedCopy = CheckedCopy::First;
const SECOND: CheckedCopy = CheckedCopy::Second;

const COMPOSE_FILE_WITH_A_NAME: &str = "name: shop\nservices: {}\n";

fn not_checked(reason: ReasonNotChecked) -> PointState {
    PointState::NotChecked { reason }
}

fn outcomes_of(
    report: &ReadinessReport,
) -> Vec<(CheckedCopy, CheckStage, &str, Option<i32>, bool)> {
    report
        .runs
        .timing
        .commands
        .iter()
        .map(|measured| {
            (
                measured.copy,
                measured.stage,
                measured.command.as_str(),
                measured.exit_code,
                measured.timed_out,
            )
        })
        .collect()
}

fn measured_in_the_journal(stage: &ReadinessStage) -> Vec<(String, u64)> {
    stage
        .tasks
        .events()
        .into_iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::CheckCommandFinished { command, .. } => {
                Some((command, event.occurrence.duration_milliseconds.unwrap()))
            }
            _ => None,
        })
        .collect()
}

fn measured_in_the_report(report: &ReadinessReport) -> Vec<(String, u64)> {
    report
        .runs
        .timing
        .commands
        .iter()
        .map(|measured| (measured.command.clone(), measured.duration_milliseconds))
        .collect()
}

#[tokio::test]
async fn the_second_copy_is_set_up_beside_the_first_and_its_gate_runs_alone() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["note one; exit 3", "note two"]);
    stage.tasks.write_project_config(
        "[worktree]\nsetup = [\"note setup\"]\nteardown = [\"note teardown\"]\n\n[gate]\ncount = \"note count; echo 7\"\n",
    );
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(
        stage.notes(),
        [
            "setup in web-check-first of web-check-first",
            "one in web-check-first of web-check-first",
            "two in web-check-first of web-check-first",
            "count in web-check-first of web-check-first",
            "setup in web-check-second of web-check-first web-check-second",
            "teardown in web-check-first of web-check-first web-check-second",
            "one in web-check-second of web-check-second",
            "two in web-check-second of web-check-second",
            "teardown in web-check-second of web-check-second",
        ]
    );
    assert_eq!(
        stage.stages(),
        [
            (FIRST, CheckStage::Setup),
            (FIRST, CheckStage::Gate),
            (FIRST, CheckStage::TestCount),
            (SECOND, CheckStage::Setup),
            (FIRST, CheckStage::Teardown),
            (SECOND, CheckStage::Gate),
            (SECOND, CheckStage::Teardown),
        ]
    );
    assert_eq!(report.runs.copies.state, PointState::Ok);
    assert_eq!(report.runs.isolation.state, PointState::Ok);
    assert_eq!(report.runs.timing.state, PointState::Ok);
    assert_eq!(
        report.runs.repeatability,
        PointState::Problem,
        "a red gate is a problem"
    );
    assert_eq!(stage.traces(), traces_before);
    assert!(stage.copies_on_the_disk().is_empty());
}

#[tokio::test]
async fn a_green_gate_gives_a_report_with_the_duration_of_every_command_and_the_limits() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["echo checked"]);
    stage.tasks.write_project_config(
        "[worktree]\nsetup = [\"true\"]\nteardown = [\"true\"]\ntimeout = \"20m\"\n\n[gate]\ncount = \"echo 7\"\ntimeout = \"3m\"\n",
    );
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    assert!(!report.runs.have_a_problem());
    assert_eq!(report.runs.repeatability, PointState::Ok);
    assert_eq!(
        outcomes_of(&report),
        [
            (FIRST, CheckStage::Setup, "true", Some(0), false),
            (FIRST, CheckStage::Gate, "echo checked", Some(0), false),
            (FIRST, CheckStage::TestCount, "echo 7", Some(0), false),
            (SECOND, CheckStage::Setup, "true", Some(0), false),
            (FIRST, CheckStage::Teardown, "true", Some(0), false),
            (SECOND, CheckStage::Gate, "echo checked", Some(0), false),
            (SECOND, CheckStage::Teardown, "true", Some(0), false),
        ]
    );
    assert_eq!(report.runs.timing.commands[2].tests, Some(7));
    assert_eq!(
        report.runs.timing.limits,
        Some(RunLimits {
            copy_script_milliseconds: 20 * 60 * 1_000,
            gate_command_milliseconds: 3 * 60 * 1_000,
        })
    );
    assert_eq!(
        measured_in_the_report(&report),
        measured_in_the_journal(&stage)
    );
    let events = stage.tasks.events();
    let output_of_the_gate = events_named(&events, "check_command_finished")
        .into_iter()
        .find(|event| event.body.is_some())
        .unwrap();
    assert_eq!(stage.tasks.body_text(output_of_the_gate), "checked\n");
}

#[tokio::test]
async fn both_copies_hold_the_checked_commit_even_when_the_repository_goes_on() {
    let stage = ReadinessStage::new();
    let commit_of_the_human = stage
        .tasks
        .shell_command_committing_into_repository("next.txt", "$$");
    stage.describe_the_gate(&["git rev-parse HEAD", &commit_of_the_human]);
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    let events = stage.tasks.events();
    let commits: Vec<String> = events_named(&events, "check_command_finished")
        .into_iter()
        .filter(|event| {
            matches!(
                &event.occurrence.kind,
                EventKind::CheckCommandFinished { command, .. } if command == "git rev-parse HEAD"
            )
        })
        .map(|event| stage.tasks.body_text(event).trim_end().to_owned())
        .collect();
    assert_eq!(
        commits,
        [report.quick.commit.clone(), report.quick.commit.clone()]
    );
    assert_ne!(
        git(&stage.tasks.repository(), &["rev-parse", "HEAD"]),
        report.quick.commit
    );
}

fn describe_a_node_project_with_a_stack(stage: &ReadinessStage) {
    stage
        .tasks
        .commit_into_repository("package.json", "{\"scripts\": {\"test\": \"vitest\"}}\n");
    stage
        .tasks
        .commit_into_repository("package-lock.json", "{}\n");
    stage
        .tasks
        .commit_into_repository("compose.yaml", "services: {}\n");
    stage.tasks.commit_into_repository(".gitignore", ".env\n");
    stage
        .tasks
        .commit_into_repository(".env.example", "TOKEN=\n");
    write(&stage.tasks.repository().join(".env"), "TOKEN=1\n");
    for program in ["npm", "docker"] {
        stage.write_program(
            program,
            &format!("note \"{program} $* with $(ls -A | grep -c -x .env) env\""),
        );
    }
}

#[tokio::test]
async fn without_a_config_the_found_installation_runs_and_the_stack_of_the_draft_never_does() {
    let stage = ReadinessStage::new();
    describe_a_node_project_with_a_stack(&stage);
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let report = stage.report_of_a_new_check(&mut client).await;

    let commands: Vec<String> = stage
        .started_commands()
        .into_iter()
        .map(|(command, _)| command)
        .collect();
    assert!(report.draft.contains("docker compose up -d"));
    assert_eq!(
        commands,
        [
            "npm ci",
            report.quick.commands.gate[0].command.as_str(),
            "npm ci",
            report.quick.commands.gate[0].command.as_str(),
        ]
    );
    let notes = stage.notes();
    assert_eq!(notes.len(), 4, "{notes:#?}");
    assert!(
        notes
            .iter()
            .all(|note| note.starts_with("npm ") && note.contains("with 1 env")),
        "the files of the draft reach the copies: {notes:#?}"
    );
    assert_eq!(
        report.runs.isolation.state,
        not_checked(ReasonNotChecked::StackNotDescribed)
    );
    assert!(!report.runs.have_a_problem());
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn the_config_of_the_human_wins_over_what_the_draft_proposes() {
    let stage = ReadinessStage::new();
    describe_a_node_project_with_a_stack(&stage);
    stage
        .tasks
        .write_project_config("[worktree]\nsetup = [\"note own setup\"]\n");
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    let notes = stage.notes();
    assert_eq!(notes.len(), 4, "{notes:#?}");
    assert!(notes[0].starts_with("own setup in web-check-first"));
    assert!(notes[1].contains("with 0 env in web-check-first"));
    assert!(notes[2].starts_with("own setup in web-check-second"));
    assert!(notes[3].contains("with 0 env in web-check-second"));
    assert_eq!(report.runs.isolation.state, PointState::Ok);
}

#[tokio::test]
async fn a_teardown_that_would_reach_the_main_stack_keeps_the_copies_from_being_made() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["note gate"]);
    stage
        .tasks
        .commit_into_repository("compose.yaml", COMPOSE_FILE_WITH_A_NAME);
    stage.tasks.write_project_config(
        "[worktree]\nsetup = [\"note setup\"]\nteardown = [\"note teardown\"]\n",
    );
    let mut client = client_with_the_project(&stage.tasks).await;

    let refused = stage.report_of_a_new_check(&mut client).await;
    let notes_of_the_refused = stage.notes();
    let events_of_the_refused = names_of(&stage.tasks.events());
    stage
        .tasks
        .write_project_config("[worktree]\nsetup = [\"note setup\"]\n");
    let without_a_teardown = stage.report_of_a_new_check(&mut client).await;

    let no_working_copies = not_checked(ReasonNotChecked::NoWorkingCopies);
    assert_eq!(refused.runs.isolation.state, PointState::Problem);
    assert_eq!(
        refused.runs.isolation.stack_name,
        Some(FixedStackName {
            name: "shop".to_owned(),
            place: StackNamePlace::ComposeFile {
                file: "compose.yaml".to_owned()
            },
        })
    );
    assert_eq!(refused.runs.copies.state, no_working_copies);
    assert_eq!(refused.runs.timing.state, no_working_copies);
    assert_eq!(refused.runs.repeatability, no_working_copies);
    assert!(notes_of_the_refused.is_empty());
    assert!(!events_of_the_refused.contains(&"readiness_runs_planned".to_owned()));
    assert_eq!(without_a_teardown.runs.isolation.state, PointState::Ok);
    assert_eq!(stage.notes().len(), 4);
}

#[tokio::test]
async fn a_command_longer_than_the_limit_is_ended_and_the_gate_goes_on() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["hang", "note after"]);
    stage
        .tasks
        .write_project_config("[gate]\ntimeout = \"1s\"\n");
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(report.runs.timing.state, PointState::Problem);
    assert_eq!(
        outcomes_of(&report),
        [
            (FIRST, CheckStage::Gate, "hang", None, true),
            (FIRST, CheckStage::Gate, "note after", Some(0), false),
            (SECOND, CheckStage::Gate, "hang", None, true),
            (SECOND, CheckStage::Gate, "note after", Some(0), false),
        ]
    );
    assert!(report.runs.timing.commands[0].duration_milliseconds >= 1_000);
    stage.wait_for_the_end_of(stage.processes_of_the_hanging_command());
}

#[tokio::test]
async fn the_limit_of_a_setup_covers_all_its_commands_together() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["note gate"]);
    stage.tasks.write_project_config(
        "[worktree]\nsetup = [\"sleep 1\", \"hang\", \"note late\"]\ntimeout = \"2s\"\n",
    );
    let mut client = client_with_the_project(&stage.tasks).await;

    let report = stage.report_of_a_new_check(&mut client).await;

    assert_eq!(
        outcomes_of(&report),
        [
            (FIRST, CheckStage::Setup, "sleep 1", Some(0), false),
            (FIRST, CheckStage::Setup, "hang", None, true),
        ]
    );
    let of_the_hanging = report.runs.timing.commands[1].duration_milliseconds;
    assert!(
        of_the_hanging < 2_000,
        "the first command has spent a part of the limit: {of_the_hanging}"
    );
    assert_eq!(report.runs.timing.state, PointState::Problem);
    assert_eq!(
        report.runs.copies.problems,
        [CopyProblem::SetupFailed {
            copy: FIRST,
            command: "hang".to_owned(),
        }]
    );
}

#[tokio::test]
async fn a_command_longer_than_half_of_the_limit_is_no_problem_but_can_be_seen_in_the_report() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["sleep 3"]);
    stage
        .tasks
        .write_project_config("[gate]\ntimeout = \"5s\"\n");
    let mut client = client_with_the_project(&stage.tasks).await;

    let timing = stage.report_of_a_new_check(&mut client).await.runs.timing;

    assert_eq!(timing.state, PointState::Ok);
    let limit = timing.limits.unwrap().gate_command_milliseconds;
    assert_eq!(limit, 5_000);
    assert!(timing.milliseconds_of_the_longest_gate_command() > limit / 2);
}

#[tokio::test]
async fn a_failed_setup_of_the_first_copy_ends_the_runs_after_its_teardown() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["note gate"]);
    stage.tasks.write_project_config(
        "[worktree]\nsetup = [\"note setup; exit 1\", \"note next\"]\nteardown = [\"note teardown\"]\n",
    );
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(
        stage.notes(),
        [
            "setup in web-check-first of web-check-first",
            "teardown in web-check-first of web-check-first",
        ]
    );
    assert_eq!(runs.copies.state, PointState::Problem);
    assert_eq!(
        runs.copies.problems,
        [CopyProblem::SetupFailed {
            copy: FIRST,
            command: "note setup; exit 1".to_owned(),
        }]
    );
    let setup_failed = not_checked(ReasonNotChecked::SetupFailed);
    assert_eq!(runs.timing.state, setup_failed);
    assert_eq!(runs.repeatability, setup_failed);
    assert_eq!(runs.isolation.state, setup_failed);
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn a_failed_setup_of_the_second_copy_leaves_the_measurements_of_the_first() {
    let stage = ReadinessStage::new();
    let shared_directory = stage.tasks.root().join("taken-by-a-copy");
    stage.describe_the_gate(&["note gate"]);
    stage.tasks.write_project_config(&format!(
        "[worktree]\nsetup = [\"mkdir '{0}'\"]\nteardown = [\"note teardown; rm -rf '{0}'\"]\n",
        shared_directory.display()
    ));
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(
        stage.notes(),
        [
            "gate in web-check-first of web-check-first",
            "teardown in web-check-second of web-check-first web-check-second",
            "teardown in web-check-first of web-check-first",
        ]
    );
    assert!(
        matches!(
            runs.copies.problems.as_slice(),
            [CopyProblem::SetupFailed { copy: SECOND, .. }]
        ),
        "{:?}",
        runs.copies.problems
    );
    assert_eq!(runs.timing.state, PointState::Ok);
    let setup_failed = not_checked(ReasonNotChecked::SetupFailed);
    assert_eq!(runs.repeatability, setup_failed);
    assert_eq!(runs.isolation.state, setup_failed);
    assert_eq!(stage.traces(), traces_before);
}

#[tokio::test]
async fn a_failed_teardown_is_a_problem_and_the_copy_is_removed_all_the_same() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["true"]);
    stage
        .tasks
        .write_project_config("[worktree]\nteardown = [\"exit 5\", \"note next\"]\n");
    let mut client = client_with_the_project(&stage.tasks).await;
    let traces_before = stage.traces();

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert_eq!(runs.copies.state, PointState::Problem);
    assert_eq!(
        runs.copies.problems,
        [FIRST, SECOND].map(|copy| CopyProblem::TeardownFailed {
            copy,
            command: "exit 5".to_owned(),
        })
    );
    assert!(stage.notes().is_empty());
    assert_eq!(runs.repeatability, PointState::Ok);
    assert_eq!(stage.traces(), traces_before);
    assert!(stage.copies_on_the_disk().is_empty());
}

#[tokio::test]
async fn a_place_taken_by_the_human_is_a_problem_and_stays_as_it_is() {
    let stage = ReadinessStage::new();
    stage.describe_the_gate(&["note gate"]);
    let taken = stage.directory_of_the_copies().join("web-check-first");
    write(&taken.join("notes.txt"), "mine\n");
    let mut client = client_with_the_project(&stage.tasks).await;

    let runs = stage.report_of_a_new_check(&mut client).await.runs;

    assert!(
        matches!(
            runs.copies.problems.as_slice(),
            [CopyProblem::NotCreated { copy: FIRST, .. }]
        ),
        "{:?}",
        runs.copies.problems
    );
    assert_eq!(
        runs.timing.state,
        not_checked(ReasonNotChecked::NoWorkingCopies)
    );
    assert!(runs.timing.commands.iter().all(MeasuredCommand::is_green));
    assert!(stage.notes().is_empty());
    assert_eq!(
        fs::read_to_string(taken.join("notes.txt")).unwrap(),
        "mine\n"
    );
}
