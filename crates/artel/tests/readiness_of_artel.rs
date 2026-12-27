#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../artel-core/tests/loaded_settings/mod.rs"]
mod loaded_settings;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use artel_proto::{
    CheckStage, CheckedCopy, EventKind, PointState, QuickPoints, ReasonNotChecked, RunPoints,
};
use daemon_stage::{DaemonStage, git};
use loaded_settings::loaded;
use task_console::{artel_beside, arteld};

const PROJECT: &str = "artel";

const RUST_OF_THE_HUMAN_IS_LISTED: &str = "[safety]\nenv = [\"CARGO_HOME\", \"RUSTUP_HOME\"]\n";

fn repository_of_artel() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn variables_with_the_rust_of_the_human(stage: &DaemonStage) -> Vec<(&'static str, OsString)> {
    let home_of_the_human = PathBuf::from(env::var_os("HOME").unwrap());
    let directory_of = |variable: &str, name_in_the_home: &str| {
        env::var_os(variable)
            .unwrap_or_else(|| home_of_the_human.join(name_in_the_home).into_os_string())
    };
    vec![
        ("HOME", stage.home_directory().into_os_string()),
        ("PATH", env::var_os("PATH").unwrap()),
        ("CARGO_HOME", directory_of("CARGO_HOME", ".cargo")),
        ("RUSTUP_HOME", directory_of("RUSTUP_HOME", ".rustup")),
    ]
}

fn branches_and_worktrees_of(repository: &Path) -> [String; 2] {
    [
        git(repository, &["for-each-ref"]),
        git(repository, &["worktree", "list", "--porcelain"]),
    ]
}

fn points_of_the_report(stage: &DaemonStage) -> (QuickPoints, RunPoints) {
    let mut quick_points = None;
    let mut run_points = None;
    for kind in stage.kinds_of(PROJECT) {
        match kind {
            EventKind::ReadinessPointsFound(points) => quick_points = Some(points),
            EventKind::ReadinessFinished(points) => run_points = Some(points),
            _ => {}
        }
    }
    (quick_points.unwrap(), run_points.unwrap())
}

fn gate_commands_measured_in(copy: CheckedCopy, points: &RunPoints) -> Vec<&str> {
    points
        .timing
        .commands
        .iter()
        .filter(|measured| measured.copy == copy && measured.stage == CheckStage::Gate)
        .map(|measured| measured.command.as_str())
        .collect()
}

#[test]
#[ignore = "runs the whole gate of artel twice in new working copies, it takes many minutes"]
fn the_last_commit_of_artel_gets_a_whole_report() {
    let repository = repository_of_artel();
    let commit = git(&repository, &["rev-parse", "HEAD"]);
    let branches_and_worktrees = branches_and_worktrees_of(&repository);
    let stage = DaemonStage::new(arteld());
    let daemon = stage.start_daemon_with_only(&variables_with_the_rust_of_the_human(&stage));
    let registration = artel_beside(
        &stage,
        &[
            "project",
            "add",
            PROJECT,
            repository.to_str().unwrap(),
            "--no-check",
        ],
    );
    assert_eq!(registration.exit_code, Some(0), "{}", registration.errors);
    stage.write_into_data_directory(
        &format!("projects/{PROJECT}/config.toml"),
        RUST_OF_THE_HUMAN_IS_LISTED,
    );

    let check = artel_beside(&stage, &["project", "check", PROJECT]);
    println!("{}", check.output);
    let draft = artel_beside(&stage, &["project", "check", PROJECT, "--draft"]);
    println!("{}", draft.output);

    assert_eq!(check.errors, "");
    assert!(
        matches!(check.exit_code, Some(0 | 3)),
        "{:?}",
        check.exit_code
    );
    let (quick_points, run_points) = points_of_the_report(&stage);
    assert_eq!(quick_points.commit, commit);
    for state in [run_points.timing.state, run_points.repeatability.state] {
        assert!(
            matches!(state, PointState::Ok | PointState::Problem),
            "{state:?}"
        );
    }
    assert_eq!(
        run_points.isolation.state,
        PointState::NotChecked {
            reason: ReasonNotChecked::StackNotDescribed
        }
    );
    let gate: Vec<&str> = quick_points
        .commands
        .gate
        .iter()
        .map(|found| found.command.as_str())
        .collect();
    assert!(!gate.is_empty());
    for copy in [CheckedCopy::First, CheckedCopy::Second] {
        assert_eq!(gate_commands_measured_in(copy, &run_points), gate);
    }
    assert_eq!(draft.exit_code, Some(0));
    loaded(&draft.output);
    assert_eq!(
        branches_and_worktrees_of(&repository),
        branches_and_worktrees
    );
    daemon.stop();
}
