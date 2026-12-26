mod demo_repository;

use std::path::Path;

use artel_worktree::{BranchCommit, BranchSync, SyncMethod, SyncOutcome, TaskCopy};
use demo_repository::{
    DemoRepository, NeverStopped, commit_everything, git, stop_git_on_a_conflict, write,
};

const TASK: u64 = 7;
const BRANCH: &str = "feature/login";
const MAIN: &str = "refs/heads/main";
const AFTER_EVENT: u64 = 41;

const EARLIER: bool = true;
const MADE_BY_THE_TASK: bool = false;

struct TaskOnAFinishedBranch {
    repository: DemoRepository,
    copy: TaskCopy,
    start_of_the_task: String,
}

impl TaskOnAFinishedBranch {
    fn new() -> Self {
        let repository = DemoRepository::new();
        let main_copy = repository.main_copy();
        git(&main_copy, &["switch", "--quiet", "--create", BRANCH]);
        write(&main_copy.join("src/login.txt"), "login form\n");
        commit_everything(&main_copy, "Add the login");
        write(&main_copy.join("src/app.txt"), "app with the login\n");
        commit_everything(&main_copy, "Show the login");
        git(&main_copy, &["switch", "--quiet", "main"]);
        let copy = repository
            .copies("")
            .create_on_existing_branch(TASK, BRANCH)
            .unwrap();
        let start_of_the_task = copy.head_commit().unwrap();
        Self {
            repository,
            copy,
            start_of_the_task,
        }
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn commit_in_the_copy(&self, file: &str, message: &str) {
        write(&self.directory().join(file), message);
        commit_everything(self.directory(), message);
    }

    fn commit_in_main(&self, file: &str, contents: &str) {
        let main_copy = self.repository.main_copy();
        write(&main_copy.join(file), contents);
        commit_everything(&main_copy, "Change main");
    }

    fn synchronize(&self, method: SyncMethod) {
        let main_commit = git(&self.repository.main_copy(), &["rev-parse", MAIN]);
        let outcome = BranchSync::new(&self.copy, BRANCH, AFTER_EVENT)
            .run(method, &main_commit, &NeverStopped)
            .unwrap();
        assert!(matches!(outcome, SyncOutcome::Synchronized { .. }));
    }

    fn commits_above(&self, base: &str) -> Vec<BranchCommit> {
        self.copy
            .branch_state(BRANCH, base, &self.start_of_the_task)
            .unwrap()
            .commits
    }

    fn commits_above_main(&self) -> Vec<BranchCommit> {
        let common_ancestor = self.copy.lag_behind(MAIN).unwrap().common_ancestor.unwrap();
        self.commits_above(&common_ancestor)
    }

    fn still_holds_the_start_of_the_task(&self) -> bool {
        self.commits_above_main()
            .iter()
            .any(|commit| commit.commit == self.start_of_the_task)
    }
}

fn marks(commits: &[BranchCommit]) -> Vec<(&str, bool)> {
    commits
        .iter()
        .map(|commit| (commit.subject.as_str(), commit.earlier))
        .collect()
}

#[test]
fn commits_made_before_the_task_are_earlier_and_the_ones_above_its_start_are_not() {
    let task = TaskOnAFinishedBranch::new();
    task.commit_in_the_copy("src/logout.txt", "Add the logout");

    assert_eq!(
        marks(&task.commits_above_main()),
        [
            ("Add the login", EARLIER),
            ("Show the login", EARLIER),
            ("Add the logout", MADE_BY_THE_TASK),
        ]
    );
}

#[test]
fn branch_the_task_added_nothing_to_has_only_earlier_commits_before_and_after_a_rebase() {
    let task = TaskOnAFinishedBranch::new();
    let before_the_rebase = task.commits_above_main();
    task.commit_in_main("src/main.txt", "from main\n");
    task.synchronize(SyncMethod::Rebase);
    let after_the_rebase = task.commits_above_main();

    let only_earlier = [("Add the login", EARLIER), ("Show the login", EARLIER)];
    assert_eq!(marks(&before_the_rebase), only_earlier);
    assert_eq!(marks(&after_the_rebase), only_earlier);
    assert!(!task.still_holds_the_start_of_the_task());
}

#[test]
fn earlier_commits_rewritten_by_a_rebase_are_told_from_the_ones_of_the_task() {
    let task = TaskOnAFinishedBranch::new();
    task.commit_in_the_copy("src/logout.txt", "Add the logout");
    task.commit_in_main("src/main.txt", "from main\n");
    task.synchronize(SyncMethod::Rebase);
    task.commit_in_the_copy("src/profile.txt", "Add the profile");

    assert!(!task.still_holds_the_start_of_the_task());
    assert_eq!(
        marks(&task.commits_above_main()),
        [
            ("Add the login", EARLIER),
            ("Show the login", EARLIER),
            ("Add the logout", MADE_BY_THE_TASK),
            ("Add the profile", MADE_BY_THE_TASK),
        ]
    );
}

#[test]
fn merge_of_main_belongs_to_the_task_and_leaves_the_earlier_commits_as_they_were() {
    let task = TaskOnAFinishedBranch::new();
    task.commit_in_the_copy("src/logout.txt", "Add the logout");
    task.commit_in_main("src/main.txt", "from main\n");
    task.synchronize(SyncMethod::Merge);
    let subject_of_the_merge = git(task.directory(), &["log", "-1", "--format=%s"]);

    assert!(task.still_holds_the_start_of_the_task());
    assert_eq!(
        marks(&task.commits_above_main()),
        [
            ("Add the login", EARLIER),
            ("Show the login", EARLIER),
            ("Add the logout", MADE_BY_THE_TASK),
            (subject_of_the_merge.as_str(), MADE_BY_THE_TASK),
        ]
    );
}

#[test]
fn earlier_commit_changed_while_a_conflict_was_resolved_counts_as_made_by_the_task() {
    let task = TaskOnAFinishedBranch::new();
    task.commit_in_main("src/app.txt", "app of main\n");
    stop_git_on_a_conflict(task.directory(), &["rebase", "--quiet", MAIN]);
    write(
        &task.directory().join("src/app.txt"),
        "app of main with the login\n",
    );
    git(task.directory(), &["add", "--all"]);
    git(
        task.directory(),
        &["-c", "core.editor=true", "rebase", "--continue"],
    );

    assert_eq!(
        marks(&task.commits_above_main()),
        [
            ("Add the login", EARLIER),
            ("Show the login", MADE_BY_THE_TASK),
        ]
    );
}

#[test]
fn branch_measured_from_the_start_of_the_task_has_no_earlier_commits_even_after_a_rebase() {
    let task = TaskOnAFinishedBranch::new();
    task.commit_in_the_copy("src/logout.txt", "Add the logout");
    let before_the_rebase = task.commits_above(&task.start_of_the_task);
    task.commit_in_main("src/main.txt", "from main\n");
    task.synchronize(SyncMethod::Rebase);
    let after_the_rebase = task.commits_above(&task.start_of_the_task);

    assert_eq!(
        marks(&before_the_rebase),
        [("Add the logout", MADE_BY_THE_TASK)]
    );
    assert_eq!(
        marks(&after_the_rebase),
        [
            ("Change main", MADE_BY_THE_TASK),
            ("Add the login", MADE_BY_THE_TASK),
            ("Show the login", MADE_BY_THE_TASK),
            ("Add the logout", MADE_BY_THE_TASK),
        ]
    );
}
