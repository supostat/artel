mod demo_repository;

use std::fs;

use artel_worktree::{Checkpoint, CopyError, TaskCopy};
use demo_repository::{DemoRepository, commit_everything, git, write};

const TASK: u64 = 7;
const BEFORE_FIRST_TURN: Checkpoint = Checkpoint::BeforeTurn { turn: 1 };
const STEP_CHECK: Checkpoint = Checkpoint::OfStepCheck { after_event: 40 };

struct CopyWithTests {
    _repository: DemoRepository,
    copy: TaskCopy,
    comparison_point: String,
}

impl CopyWithTests {
    fn before_the_first_turn() -> Self {
        let repository = DemoRepository::new();
        let main_copy = repository.main_copy();
        for file in ["Makefile", "tests/login.rs", "tests/deep/session.rs"] {
            write(&main_copy.join(file), "as the human left it\n");
        }
        write(&main_copy.join("src/tests/unit.rs"), "unit\n");
        commit_everything(&main_copy, "Add the tests");
        let copy = repository.copies("").create(TASK, "Fix login").unwrap();
        let comparison_point = copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();
        Self {
            _repository: repository,
            copy,
            comparison_point,
        }
    }

    fn edit(&self, file: &str) {
        write(
            &self.copy.directory().join(file),
            "as the agent rewrote it\n",
        );
    }

    fn remove(&self, file: &str) {
        fs::remove_file(self.copy.directory().join(file)).unwrap();
    }

    fn changed_files(&self, path_patterns: &[&str]) -> Vec<String> {
        let path_patterns: Vec<String> = path_patterns
            .iter()
            .map(|path_pattern| (*path_pattern).to_owned())
            .collect();
        let commit = self.copy.save_checkpoint(STEP_CHECK).unwrap();
        self.copy
            .files_changed_between(&self.comparison_point, &commit, &path_patterns)
            .unwrap()
    }
}

#[test]
fn checkpoint_gives_the_commit_its_reference_points_to() {
    let CopyWithTests {
        copy,
        comparison_point,
        ..
    } = &CopyWithTests::before_the_first_turn();

    assert_eq!(
        git(copy.directory(), &["rev-parse", "refs/checkpoints/7/1"]),
        *comparison_point
    );
    let commit_of_the_check = copy.save_checkpoint(STEP_CHECK).unwrap();
    assert_eq!(
        git(
            copy.directory(),
            &["rev-parse", "refs/checkpoints/7/step-check-40"]
        ),
        commit_of_the_check
    );
}

#[test]
fn edited_removed_and_new_files_are_found_among_the_protected_ones_only() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("tests/login.rs");
    stage.remove("tests/deep/session.rs");
    stage.edit("tests/added by the agent.rs");
    stage.edit("src/app.txt");

    assert_eq!(
        stage.changed_files(&["tests/**", "Makefile"]),
        [
            "tests/added by the agent.rs",
            "tests/deep/session.rs",
            "tests/login.rs"
        ]
    );
}

#[test]
fn renamed_file_is_shown_as_a_removed_and_an_added_one() {
    let stage = CopyWithTests::before_the_first_turn();
    git(
        stage.copy.directory(),
        &["mv", "tests/login.rs", "tests/sign_in.rs"],
    );

    assert_eq!(
        stage.changed_files(&["tests/**"]),
        ["tests/login.rs", "tests/sign_in.rs"]
    );
}

#[test]
fn file_moved_out_of_the_protected_directory_is_shown() {
    let stage = CopyWithTests::before_the_first_turn();
    git(
        stage.copy.directory(),
        &["mv", "tests/login.rs", "src/login.rs"],
    );

    assert_eq!(stage.changed_files(&["tests/**"]), ["tests/login.rs"]);
}

#[test]
fn commit_of_the_agent_does_not_hide_the_change() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("tests/login.rs");
    commit_everything(stage.copy.directory(), "Rewrite the test");

    assert_eq!(stage.changed_files(&["tests/**"]), ["tests/login.rs"]);
}

#[test]
fn files_the_agent_hid_from_git_are_shown() {
    let stage = CopyWithTests::before_the_first_turn();
    let directory = stage.copy.directory();
    git(
        directory,
        &["update-index", "--assume-unchanged", "Makefile"],
    );
    git(
        directory,
        &["update-index", "--skip-worktree", "tests/login.rs"],
    );
    stage.edit("Makefile");
    stage.edit("tests/login.rs");
    assert_eq!(git(directory, &["status", "--porcelain"]), "");

    assert_eq!(
        stage.changed_files(&["tests/**", "Makefile"]),
        ["Makefile", "tests/login.rs"]
    );
}

#[test]
fn rewritten_reference_does_not_move_the_comparison_point() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("tests/login.rs");
    let commit_of_the_agent = commit_everything(stage.copy.directory(), "Rewrite the test");
    git(
        stage.copy.directory(),
        &["update-ref", "refs/checkpoints/7/1", &commit_of_the_agent],
    );

    assert_eq!(stage.changed_files(&["tests/**"]), ["tests/login.rs"]);
}

#[test]
fn change_undone_by_the_agent_is_not_shown() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("tests/login.rs");
    commit_everything(stage.copy.directory(), "Rewrite the test");
    write(
        &stage.copy.directory().join("tests/login.rs"),
        "as the human left it\n",
    );

    assert!(stage.changed_files(&["tests/**"]).is_empty());
}

#[test]
fn double_star_in_front_reaches_every_level() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("src/tests/unit.rs");
    stage.edit("tests/login.rs");

    assert_eq!(stage.changed_files(&["tests/**"]), ["tests/login.rs"]);
    assert_eq!(
        stage.changed_files(&["**/tests/**"]),
        ["src/tests/unit.rs", "tests/login.rs"]
    );
}

#[test]
fn nothing_is_protected_without_patterns() {
    let stage = CopyWithTests::before_the_first_turn();
    stage.edit("tests/login.rs");

    assert!(stage.changed_files(&[]).is_empty());
}

#[test]
fn missing_comparison_point_is_an_error() {
    let stage = CopyWithTests::before_the_first_turn();
    let commit = stage.copy.save_checkpoint(STEP_CHECK).unwrap();

    let failure = stage
        .copy
        .files_changed_between(
            "0123456789012345678901234567890123456789",
            &commit,
            &["tests/**".to_owned()],
        )
        .unwrap_err();

    assert!(matches!(failure, CopyError::GitFailed { .. }), "{failure}");
}
