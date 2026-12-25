mod demo_repository;

use std::fs;
use std::path::Path;

use artel_worktree::{
    AcceptedState, BranchSync, Checkpoint, CopyError, SyncMethod, SyncOutcome, TaskCopy,
};
use demo_repository::{
    DemoRepository, NeverStopped, commit_everything, git, read, stop_git_on_a_conflict, write,
};

const TASK: u64 = 7;
const BRANCH: &str = "task/7-fix-login";
const MAIN: &str = "refs/heads/main";
const BEFORE_FIRST_TURN: Checkpoint = Checkpoint::BeforeTurn { turn: 1 };
const PROTECTED_TESTS: &str = "tests/**";
const BOTH_METHODS: [SyncMethod; 2] = [SyncMethod::Rebase, SyncMethod::Merge];

const LOGIN_TEST: &str = "tests/login.rs";
const SESSION_TEST: &str = "tests/session.rs";
const AS_THE_HUMAN_LEFT_IT: &str = "first\nsecond\nthird\nfourth\nfifth\n";
const FIRST_LINE_CHANGED_IN_MAIN: &str = "main\nsecond\nthird\nfourth\nfifth\n";
const LAST_LINE_CHANGED_BY_THE_AGENT: &str = "first\nsecond\nthird\nfourth\nagent\n";
const FIRST_LINE_CHANGED_BY_THE_AGENT: &str = "agent\nsecond\nthird\nfourth\nfifth\n";
const BOTH_LINES_CHANGED: &str = "main\nsecond\nthird\nfourth\nagent\n";

struct TaskWithTests {
    repository: DemoRepository,
    copy: TaskCopy,
    accepted_commit: String,
    checks: u64,
}

impl TaskWithTests {
    fn before_the_first_turn() -> Self {
        let repository = DemoRepository::new();
        let main_copy = repository.main_copy();
        for test in [LOGIN_TEST, SESSION_TEST] {
            write(&main_copy.join(test), AS_THE_HUMAN_LEFT_IT);
        }
        commit_everything(&main_copy, "Add the tests");
        let copy = repository.copies("").create(TASK, "Fix login").unwrap();
        let accepted_commit = copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();
        Self {
            repository,
            copy,
            accepted_commit,
            checks: 0,
        }
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn commit_of_the_agent(&self, file: &str, contents: &str) {
        write(&self.directory().join(file), contents);
        commit_everything(self.directory(), &format!("Change {file} as the agent"));
    }

    fn commit_in_main(&self, file: &str, contents: &str) {
        let main_copy = self.repository.main_copy();
        write(&main_copy.join(file), contents);
        commit_everything(&main_copy, &format!("Change {file} in main"));
    }

    fn removal_in_main(&self, file: &str) {
        let main_copy = self.repository.main_copy();
        fs::remove_file(main_copy.join(file)).unwrap();
        commit_everything(&main_copy, &format!("Remove {file} in main"));
    }

    fn synchronize(&self, method: SyncMethod) {
        let main_commit = git(&self.repository.main_copy(), &["rev-parse", "main"]);
        let outcome = BranchSync::new(&self.copy, BRANCH, 41)
            .run(method, &main_commit, &NeverStopped)
            .unwrap();
        assert!(
            matches!(outcome, SyncOutcome::Synchronized { .. }),
            "{outcome:?}"
        );
    }

    fn take_main_in_with_a_conflict_resolved_to(
        &self,
        method: SyncMethod,
        file: &str,
        contents: &str,
    ) {
        let (command, going_on) = match method {
            SyncMethod::Rebase => ("rebase", ["rebase", "--continue"]),
            SyncMethod::Merge => ("merge", ["merge", "--continue"]),
        };
        stop_git_on_a_conflict(self.directory(), &[command, "main"]);
        write(&self.directory().join(file), contents);
        git(self.directory(), &["add", "--all"]);
        git(
            self.directory(),
            &["-c", "core.editor=true", going_on[0], going_on[1]],
        );
    }

    fn check(&mut self) -> (String, Vec<String>) {
        self.checks += 1;
        let checked_commit = self
            .copy
            .save_checkpoint(Checkpoint::OfStepCheck {
                after_event: self.checks,
            })
            .unwrap();
        let base = self.copy.lag_behind(MAIN).unwrap().common_ancestor.unwrap();
        let changed_files =
            AcceptedState::moved_to_the_base(&self.copy, &self.accepted_commit, &base)
                .unwrap()
                .files_changed_in(&checked_commit, &[PROTECTED_TESTS.to_owned()])
                .unwrap();
        (checked_commit, changed_files)
    }

    fn changed_files(&mut self) -> Vec<String> {
        self.check().1
    }

    fn accept_the_step(&mut self) {
        self.accepted_commit = self.check().0;
    }
}

fn standing_of(copy: &Path) -> String {
    [
        &["rev-parse", "HEAD"][..],
        &["symbolic-ref", "HEAD"],
        &["status", "--porcelain"],
        &["write-tree"],
    ]
    .map(|arguments| git(copy, arguments))
    .join("\n")
}

#[test]
fn change_that_came_from_main_is_not_a_change_of_the_agent() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent("src/feature.txt", "feature\n");
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);
        task.commit_in_main("tests/added in main.rs", "added\n");
        task.removal_in_main(SESSION_TEST);

        task.synchronize(method);

        assert_eq!(task.changed_files(), Vec::<String>::new(), "{method:?}");
    }
}

#[test]
fn change_of_the_agent_is_shown_among_the_changes_of_main() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(SESSION_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        task.synchronize(method);

        assert_eq!(task.changed_files(), [SESSION_TEST], "{method:?}");
    }
}

#[test]
fn file_changed_on_both_sides_is_shown_because_of_the_agent() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(LOGIN_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        task.synchronize(method);

        assert_eq!(
            read(&task.directory().join(LOGIN_TEST)),
            BOTH_LINES_CHANGED,
            "{method:?}"
        );
        assert_eq!(task.changed_files(), [LOGIN_TEST], "{method:?}");
    }
}

#[test]
fn accepted_change_is_not_shown_again_when_main_changes_the_same_file() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(LOGIN_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
        task.accept_the_step();
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        task.synchronize(method);

        assert_eq!(
            read(&task.directory().join(LOGIN_TEST)),
            BOTH_LINES_CHANGED,
            "{method:?}"
        );
        assert_eq!(task.changed_files(), Vec::<String>::new(), "{method:?}");
    }
}

#[test]
fn main_taken_in_by_the_agent_itself_is_not_its_change() {
    for command in ["rebase", "merge"] {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(SESSION_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        git(task.directory(), &[command, "--quiet", "main"]);

        assert_eq!(task.changed_files(), [SESSION_TEST], "{command}");
    }
}

#[test]
fn edit_made_under_cover_of_the_merge_is_shown() {
    let mut task = TaskWithTests::before_the_first_turn();
    task.commit_of_the_agent("src/feature.txt", "feature\n");
    task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

    git(task.directory(), &["merge", "--no-commit", "main"]);
    write(&task.directory().join(SESSION_TEST), "weakened\n");
    commit_everything(task.directory(), "Merge main");

    assert_eq!(task.changed_files(), [SESSION_TEST]);
}

#[test]
fn resolution_of_a_conflict_in_a_protected_file_is_shown() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(LOGIN_TEST, FIRST_LINE_CHANGED_BY_THE_AGENT);
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        task.take_main_in_with_a_conflict_resolved_to(method, LOGIN_TEST, "resolved\n");

        assert_eq!(task.changed_files(), [LOGIN_TEST], "{method:?}");
    }
}

#[test]
fn accepted_file_in_conflict_with_main_is_shown_however_it_is_resolved() {
    for resolution in [
        "resolved\n",
        FIRST_LINE_CHANGED_IN_MAIN,
        FIRST_LINE_CHANGED_BY_THE_AGENT,
    ] {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(LOGIN_TEST, FIRST_LINE_CHANGED_BY_THE_AGENT);
        task.accept_the_step();
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

        task.take_main_in_with_a_conflict_resolved_to(SyncMethod::Merge, LOGIN_TEST, resolution);

        assert_eq!(task.changed_files(), [LOGIN_TEST], "{resolution}");
    }
}

#[test]
fn accepted_file_that_main_removed_is_shown_when_the_agent_keeps_it() {
    let mut task = TaskWithTests::before_the_first_turn();
    task.commit_of_the_agent(LOGIN_TEST, FIRST_LINE_CHANGED_BY_THE_AGENT);
    task.accept_the_step();
    task.removal_in_main(LOGIN_TEST);

    task.take_main_in_with_a_conflict_resolved_to(
        SyncMethod::Merge,
        LOGIN_TEST,
        FIRST_LINE_CHANGED_BY_THE_AGENT,
    );

    assert_eq!(task.changed_files(), [LOGIN_TEST]);
}

#[test]
fn conflict_outside_the_protected_paths_is_not_shown() {
    let mut task = TaskWithTests::before_the_first_turn();
    task.commit_of_the_agent("src/app.txt", "ours\n");
    task.accept_the_step();
    task.commit_in_main("src/app.txt", "theirs\n");
    task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

    task.take_main_in_with_a_conflict_resolved_to(SyncMethod::Merge, "src/app.txt", "both\n");

    assert_eq!(task.changed_files(), Vec::<String>::new());
}

#[test]
fn state_accepted_after_one_sync_is_moved_by_the_next_one() {
    for method in BOTH_METHODS {
        let mut task = TaskWithTests::before_the_first_turn();
        task.commit_of_the_agent(SESSION_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
        task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);
        task.synchronize(method);
        task.accept_the_step();
        task.commit_in_main("tests/added in main.rs", "added\n");

        task.synchronize(method);

        assert_eq!(task.changed_files(), Vec::<String>::new(), "{method:?}");
    }
}

#[test]
fn main_that_went_ahead_without_a_sync_moves_nothing() {
    let mut task = TaskWithTests::before_the_first_turn();
    task.commit_of_the_agent(SESSION_TEST, LAST_LINE_CHANGED_BY_THE_AGENT);
    task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);

    assert_eq!(task.changed_files(), [SESSION_TEST]);
}

#[test]
fn comparison_leaves_the_copy_as_it_was() {
    let mut task = TaskWithTests::before_the_first_turn();
    task.commit_of_the_agent(LOGIN_TEST, FIRST_LINE_CHANGED_BY_THE_AGENT);
    task.accept_the_step();
    task.commit_in_main(LOGIN_TEST, FIRST_LINE_CHANGED_IN_MAIN);
    task.take_main_in_with_a_conflict_resolved_to(SyncMethod::Merge, LOGIN_TEST, "resolved\n");
    write(&task.directory().join("left.txt"), "left\n");
    let standing_before = standing_of(task.directory());

    task.changed_files();

    assert_eq!(standing_of(task.directory()), standing_before);
}

#[test]
fn accepted_commit_that_is_gone_is_an_error() {
    let mut task = TaskWithTests::before_the_first_turn();
    let base = task.accepted_commit.clone();
    let checked_commit = task.check().0;
    let commit_that_is_gone = "1".repeat(40);

    for (accepted_commit, base) in [(&commit_that_is_gone, &base), (&base, &commit_that_is_gone)] {
        let failure = AcceptedState::moved_to_the_base(&task.copy, accepted_commit, base)
            .and_then(|accepted_state| {
                accepted_state.files_changed_in(&checked_commit, &[PROTECTED_TESTS.to_owned()])
            })
            .unwrap_err();

        assert!(matches!(failure, CopyError::GitFailed { .. }), "{failure}");
    }
}
