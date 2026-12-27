mod demo_repository;

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use artel_worktree::{Checkpoint, CopyError, ProjectCopies, TaskCopy, UncommittedChanges};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, commit_everything, git, read, start_a_repository_in,
    stop_git_on_a_conflict, write,
};

const TASK: u64 = 7;
const BRANCH: &str = "task/7-fix-login";
const REFERENCE: &str = "refs/checkpoints/7/before-removal";

type ChangeOfTheTask = fn(&ClosedTask);

struct ClosedTask {
    repository: DemoRepository,
    copy: TaskCopy,
}

impl ClosedTask {
    fn with_everything_committed() -> Self {
        let repository = DemoRepository::with_paths_outside_git();
        let copy = repository
            .copies(PATHS_OUTSIDE_GIT)
            .create(TASK, "Fix login")
            .unwrap();
        write(&copy.directory().join("src/login.txt"), "login form\n");
        commit_everything(copy.directory(), "Add the login form");
        Self { repository, copy }
    }

    fn with_unfinished_work() -> Self {
        let closed_task = Self::with_everything_committed();
        write(&closed_task.directory().join("src/app.txt"), "half done\n");
        write(&closed_task.directory().join("notes/draft.txt"), "draft\n");
        closed_task
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn copies(&self) -> ProjectCopies {
        self.repository.copies(PATHS_OUTSIDE_GIT)
    }

    fn git_of_the_main_copy(&self, arguments: &[&str]) -> String {
        git(&self.repository.main_copy(), arguments)
    }

    fn tip_of_the_branch(&self) -> String {
        self.git_of_the_main_copy(&["rev-parse", BRANCH])
    }

    fn checkpoints(&self) -> String {
        self.git_of_the_main_copy(&["for-each-ref", "--format=%(refname)", "refs/checkpoints"])
    }

    fn file_in_the_checkpoint(&self, path: &str) -> String {
        self.git_of_the_main_copy(&["show", &format!("{REFERENCE}:{path}")])
    }

    fn remove(&self) -> Result<(), CopyError> {
        self.copies()
            .remove_with_a_checkpoint(TASK, self.directory(), BRANCH)
    }

    fn obstacle(&self) -> CopyError {
        self.remove().unwrap_err()
    }

    fn saved_uncommitted_work(&self) -> Option<String> {
        self.copies()
            .uncommitted_work_saved_before_the_removal(TASK)
            .unwrap()
    }

    fn lock(&self, options: &[&str]) {
        let directory = self.directory().to_str().unwrap();
        self.git_of_the_main_copy(&[&["worktree", "lock"], options, &[directory]].concat());
    }

    fn assert_the_copy_is_gone(&self) {
        assert!(!self.directory().exists());
        assert_eq!(self.copies().of_task(TASK).unwrap(), None);
    }
}

fn status_of(copy: &TaskCopy) -> String {
    git(
        copy.directory(),
        &["status", "--porcelain", "--untracked-files=all"],
    )
}

#[test]
fn copy_with_unfinished_work_is_removed_and_the_work_stays_in_the_checkpoint() {
    let closed_task = ClosedTask::with_unfinished_work();
    let tip_of_the_branch = closed_task.tip_of_the_branch();

    closed_task.remove().unwrap();

    closed_task.assert_the_copy_is_gone();
    assert_eq!(closed_task.tip_of_the_branch(), tip_of_the_branch);
    assert_eq!(
        closed_task.git_of_the_main_copy(&["rev-parse", &format!("{REFERENCE}^")]),
        tip_of_the_branch
    );
    assert_eq!(
        closed_task.file_in_the_checkpoint("src/app.txt"),
        "half done"
    );
    assert_eq!(
        closed_task.file_in_the_checkpoint("notes/draft.txt"),
        "draft"
    );
    assert_eq!(
        closed_task.saved_uncommitted_work().as_deref(),
        Some(REFERENCE)
    );
}

#[test]
fn clean_copy_gets_a_checkpoint_that_holds_no_uncommitted_work() {
    let closed_task = ClosedTask::with_everything_committed();
    let tip_of_the_branch = closed_task.tip_of_the_branch();

    closed_task.remove().unwrap();

    closed_task.assert_the_copy_is_gone();
    assert_eq!(closed_task.tip_of_the_branch(), tip_of_the_branch);
    assert_eq!(closed_task.checkpoints(), REFERENCE);
    assert_eq!(closed_task.saved_uncommitted_work(), None);
}

#[test]
fn removal_that_stopped_after_the_checkpoint_goes_on_with_the_same_one() {
    let closed_task = ClosedTask::with_unfinished_work();
    let commit_of_the_checkpoint = closed_task
        .copy
        .save_checkpoint(Checkpoint::BeforeRemoval)
        .unwrap();

    closed_task.remove().unwrap();

    closed_task.assert_the_copy_is_gone();
    assert_eq!(
        closed_task.git_of_the_main_copy(&["rev-parse", REFERENCE]),
        commit_of_the_checkpoint
    );
}

#[test]
fn copy_that_differs_from_its_checkpoint_stays_and_the_checkpoint_is_not_written_over() {
    let changes: [(&str, ChangeOfTheTask); 3] = [
        ("half removed", |closed_task| {
            fs::remove_dir_all(closed_task.directory().join("src")).unwrap();
            fs::remove_dir_all(closed_task.directory().join("notes")).unwrap();
        }),
        ("edited", |closed_task| {
            write(
                &closed_task.directory().join("src/app.txt"),
                "a later edit\n",
            );
        }),
        ("committed", |closed_task| {
            commit_everything(closed_task.directory(), "Commit after all");
        }),
    ];
    for (change, make_the_change) in changes {
        let closed_task = ClosedTask::with_unfinished_work();
        let commit_of_the_checkpoint = closed_task
            .copy
            .save_checkpoint(Checkpoint::BeforeRemoval)
            .unwrap();
        make_the_change(&closed_task);
        let files_after_the_change = status_of(&closed_task.copy);

        for _ in 0..2 {
            let obstacle = closed_task.obstacle();
            assert!(
                matches!(
                    &obstacle,
                    CopyError::CopyChangedSinceTheCheckpoint { task: TASK, reference }
                        if reference == REFERENCE
                ),
                "{change}: {obstacle}"
            );
        }

        assert_eq!(
            closed_task.git_of_the_main_copy(&["rev-parse", REFERENCE]),
            commit_of_the_checkpoint,
            "{change}"
        );
        assert_eq!(
            status_of(&closed_task.copy),
            files_after_the_change,
            "{change}"
        );
        closed_task
            .copies()
            .remove(TASK, UncommittedChanges::Discard)
            .unwrap();
        closed_task.assert_the_copy_is_gone();
    }
}

#[test]
fn copy_deleted_by_hand_leaves_the_list_of_git_without_a_checkpoint() {
    let closed_task = ClosedTask::with_unfinished_work();
    fs::remove_dir_all(closed_task.directory()).unwrap();

    for what_is_left in ["the record of git", "nothing"] {
        closed_task.remove().unwrap();

        closed_task.assert_the_copy_is_gone();
        assert_eq!(closed_task.checkpoints(), "", "{what_is_left} was left");
        assert_eq!(closed_task.saved_uncommitted_work(), None);
    }
    closed_task
        .copies()
        .create_on_existing_branch(TASK + 1, BRANCH)
        .unwrap();
}

#[test]
fn locked_copy_stays_with_the_reason_of_the_lock() {
    let locks: [(&[&str], &str); 2] = [
        (&[], "the working copy is locked with `git worktree lock`"),
        (
            &["--reason", "демо для заказчика"],
            "the working copy is locked with `git worktree lock`: демо для заказчика",
        ),
    ];
    for (options, expected_obstacle) in locks {
        let closed_task = ClosedTask::with_unfinished_work();
        closed_task.lock(options);

        assert_eq!(closed_task.obstacle().to_string(), expected_obstacle);

        assert_eq!(
            read(&closed_task.directory().join("src/app.txt")),
            "half done\n"
        );
        assert_eq!(closed_task.checkpoints(), "");
        closed_task.git_of_the_main_copy(&[
            "worktree",
            "unlock",
            closed_task.directory().to_str().unwrap(),
        ]);
        closed_task.remove().unwrap();
        closed_task.assert_the_copy_is_gone();
    }
}

#[test]
fn locked_copy_on_a_disk_that_is_not_there_keeps_its_record() {
    let closed_task = ClosedTask::with_unfinished_work();
    closed_task.lock(&["--reason", "on a removable disk"]);
    let place_of_the_removed_disk = closed_task.repository.root().join("removed-disk");
    fs::rename(closed_task.directory(), &place_of_the_removed_disk).unwrap();

    let obstacle = closed_task.obstacle();

    assert!(
        matches!(obstacle, CopyError::CopyIsLocked { .. }),
        "{obstacle}"
    );
    assert!(closed_task.copies().of_task(TASK).unwrap().is_some());
}

#[test]
fn copy_whose_files_a_checkpoint_would_not_bring_back_stays_with_the_reason() {
    let changes: [(ChangeOfTheTask, &str); 4] = [
        (
            |closed_task| {
                let main_copy = closed_task.repository.main_copy();
                write(&main_copy.join("src/login.txt"), "login form of main\n");
                git(&main_copy, &["add", "src/login.txt"]);
                git(
                    &main_copy,
                    &["commit", "--quiet", "--message", "Edit in main"],
                );
                stop_git_on_a_conflict(closed_task.directory(), &["rebase", "main"]);
            },
            "the working copy is in the middle of `git rebase`",
        ),
        (
            |closed_task| {
                git(
                    closed_task.directory(),
                    &["switch", "--quiet", "--create", "experiment"],
                );
            },
            "the working copy stands on branch experiment and not on its own, task/7-fix-login",
        ),
        (
            |closed_task| {
                git(
                    closed_task.directory(),
                    &["switch", "--quiet", "--detach", "HEAD"],
                );
            },
            "the working copy stands on no branch, its own is task/7-fix-login",
        ),
        (
            |closed_task| start_a_repository_in(&closed_task.directory().join("tools/library")),
            "tools/library in the working copy is a git repository of its own, \
             its files are not saved together with the copy",
        ),
    ];
    for (make_the_change, expected_obstacle) in changes {
        let closed_task = ClosedTask::with_everything_committed();
        make_the_change(&closed_task);
        let files_after_the_change = status_of(&closed_task.copy);

        assert_eq!(closed_task.obstacle().to_string(), expected_obstacle);

        assert_eq!(status_of(&closed_task.copy), files_after_the_change);
        assert_eq!(closed_task.checkpoints(), "", "{expected_obstacle}");
    }
}

#[test]
fn directory_git_could_not_delete_is_not_taken_for_a_removed_copy() {
    let closed_task = ClosedTask::with_unfinished_work();
    let directory_nobody_writes_to = closed_task.directory().join("vendor.log/packages");
    write(&directory_nobody_writes_to.join("package.txt"), "package\n");
    fs::set_permissions(&directory_nobody_writes_to, Permissions::from_mode(0o555)).unwrap();

    let failure_of_git = closed_task.obstacle();
    let obstacle_after_the_failure = closed_task.obstacle();

    assert!(
        matches!(
            &failure_of_git,
            CopyError::GitFailed { output, .. } if output.contains("failed to delete")
        ),
        "{failure_of_git}"
    );
    assert!(
        matches!(
            &obstacle_after_the_failure,
            CopyError::DirectoryLeftOnTheDisk { directory } if directory == closed_task.directory()
        ),
        "{obstacle_after_the_failure}"
    );
    assert_eq!(
        closed_task.saved_uncommitted_work().as_deref(),
        Some(REFERENCE)
    );

    fs::set_permissions(&directory_nobody_writes_to, Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(closed_task.directory()).unwrap();
    closed_task.remove().unwrap();
    closed_task.assert_the_copy_is_gone();
}
