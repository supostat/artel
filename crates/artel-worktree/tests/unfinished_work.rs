mod demo_repository;

use std::fs;
use std::path::Path;

use artel_worktree::{Checkpoint, CopyError, ProjectCopies, TaskCopy};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, commit_everything, git, read, stop_git_on_a_conflict, write,
};

const CLOSED_TASK: u64 = 7;
const NEXT_TASK: u64 = 8;
const BRANCH: &str = "task/7-fix-login";
const BEFORE_REOPENING: Checkpoint = Checkpoint::BeforeReopening { event: 40 };
const REFERENCE: &str = "refs/checkpoints/7/before-reopening-40";

type ChangeOfTheCopy = fn(&Path);

struct ClosedTask {
    repository: DemoRepository,
    copy: TaskCopy,
}

impl ClosedTask {
    fn with_unfinished_work() -> Self {
        let closed_task = Self::with_everything_committed();
        let directory = closed_task.directory();
        write(&directory.join("src/app.txt"), "half of the second edit\n");
        write(&directory.join("notes/draft.txt"), "draft\n");
        fs::remove_file(directory.join("README.md")).unwrap();
        closed_task
    }

    fn with_everything_committed() -> Self {
        let repository = DemoRepository::with_paths_outside_git();
        let copy = repository
            .copies(PATHS_OUTSIDE_GIT)
            .create(CLOSED_TASK, "Fix login")
            .unwrap();
        write(&copy.directory().join("src/app.txt"), "first edit\n");
        write(&copy.directory().join("src/login.txt"), "login form\n");
        commit_everything(copy.directory(), "Add the login form");
        Self { repository, copy }
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn copies(&self) -> ProjectCopies {
        self.repository.copies(PATHS_OUTSIDE_GIT)
    }

    fn save(&self) {
        self.copy.save_checkpoint(BEFORE_REOPENING).unwrap();
    }

    fn copy_of_the_next_task(&self) -> TaskCopy {
        self.copies()
            .remove_if_saved_in(REFERENCE, CLOSED_TASK)
            .unwrap();
        self.copies()
            .create_on_existing_branch(NEXT_TASK, BRANCH)
            .unwrap()
    }

    fn copy_with_the_files_laid_out(&self) -> TaskCopy {
        self.save();
        let next_copy = self.copy_of_the_next_task();
        next_copy.lay_out_the_files_of(REFERENCE).unwrap();
        next_copy
    }

    fn obstacle(&self) -> String {
        self.copy
            .refuse_files_that_cannot_be_carried_over(BRANCH)
            .unwrap_err()
            .to_string()
    }
}

fn status_of(copy: &TaskCopy) -> String {
    git(
        copy.directory(),
        &["status", "--porcelain", "--untracked-files=all"],
    )
}

fn assert_holds_the_unfinished_work(copy: &TaskCopy) {
    assert_eq!(
        status_of(copy),
        " D README.md\n M src/app.txt\n?? notes/draft.txt"
    );
    let directory = copy.directory();
    assert_eq!(
        read(&directory.join("src/app.txt")),
        "half of the second edit\n"
    );
    assert_eq!(read(&directory.join("notes/draft.txt")), "draft\n");
    assert_eq!(read(&directory.join("src/login.txt")), "login form\n");
}

#[test]
fn edited_new_and_deleted_files_go_on_uncommitted_on_the_tip_of_the_branch() {
    let closed_task = ClosedTask::with_unfinished_work();
    let main_copy = closed_task.repository.main_copy();
    let tip_of_the_branch = git(&main_copy, &["rev-parse", BRANCH]);

    let next_copy = closed_task.copy_with_the_files_laid_out();

    assert!(!closed_task.directory().exists());
    assert_holds_the_unfinished_work(&next_copy);
    assert_eq!(
        git(next_copy.directory(), &["symbolic-ref", "--short", "HEAD"]),
        BRANCH
    );
    assert_eq!(git(&main_copy, &["rev-parse", BRANCH]), tip_of_the_branch);
    assert_eq!(
        git(&main_copy, &["rev-parse", &format!("{REFERENCE}^")]),
        tip_of_the_branch
    );
}

#[test]
fn files_from_the_index_go_on_outside_of_it() {
    let closed_task = ClosedTask::with_unfinished_work();
    git(closed_task.directory(), &["add", "--all"]);

    let next_copy = closed_task.copy_with_the_files_laid_out();

    assert_holds_the_unfinished_work(&next_copy);
}

#[test]
fn edit_hidden_from_git_by_a_flag_goes_on_in_plain_sight() {
    for flag in ["--assume-unchanged", "--skip-worktree"] {
        let closed_task = ClosedTask::with_everything_committed();
        let directory = closed_task.directory();
        git(directory, &["update-index", flag, "src/app.txt"]);
        write(&directory.join("src/app.txt"), "hidden edit\n");
        assert_eq!(status_of(&closed_task.copy), "", "{flag}");

        let next_copy = closed_task.copy_with_the_files_laid_out();

        assert_eq!(status_of(&next_copy), " M src/app.txt", "{flag}");
        assert_eq!(
            read(&next_copy.directory().join("src/app.txt")),
            "hidden edit\n",
            "{flag}"
        );
    }
}

#[test]
fn layout_that_was_cut_short_is_repeated_to_the_same_files() {
    let closed_task = ClosedTask::with_unfinished_work();
    let next_copy = closed_task.copy_with_the_files_laid_out();
    let directory = next_copy.directory();

    next_copy.lay_out_the_files_of(REFERENCE).unwrap();
    assert_holds_the_unfinished_work(&next_copy);

    git(directory, &["read-tree", REFERENCE]);
    write(&directory.join("src/app.txt"), "half wri");
    write(&directory.join("README.md"), "not deleted yet\n");
    fs::remove_file(directory.join("notes/draft.txt")).unwrap();
    git(directory, &["update-index", "--add", "README.md"]);

    next_copy.lay_out_the_files_of(REFERENCE).unwrap();
    assert_holds_the_unfinished_work(&next_copy);
}

#[test]
fn layout_leaves_the_paths_outside_git_in_place() {
    let closed_task = ClosedTask::with_unfinished_work();

    let next_copy = closed_task.copy_with_the_files_laid_out();

    let directory = next_copy.directory();
    assert_eq!(
        read(&directory.join("vendor-cache/package/index.txt")),
        "cached package\n"
    );
    assert_eq!(
        read(&directory.join("settings/local.toml")),
        "token = \"local\"\n"
    );
}

#[test]
fn copy_that_changed_after_it_was_saved_is_not_removed() {
    let changes: [(&str, ChangeOfTheCopy); 6] = [
        ("an edit", |directory| {
            write(&directory.join("src/app.txt"), "later edit\n");
        }),
        ("a new file", |directory| {
            write(&directory.join("later.txt"), "later\n");
        }),
        ("a deletion", |directory| {
            fs::remove_file(directory.join("src/login.txt")).unwrap();
        }),
        ("an edit under a flag", |directory| {
            git(
                directory,
                &["update-index", "--assume-unchanged", "src/login.txt"],
            );
            write(&directory.join("src/login.txt"), "hidden edit\n");
        }),
        ("a repository without commits", |directory| {
            start_a_repository_without_commits_in(&directory.join("tools/library"));
        }),
        ("a commit of the same files", |directory| {
            commit_everything(directory, "Commit after all");
        }),
    ];
    for (change, make_the_change) in changes {
        let closed_task = ClosedTask::with_unfinished_work();
        closed_task.save();
        make_the_change(closed_task.directory());
        let files_after_the_change = status_of(&closed_task.copy);

        let refusal = closed_task
            .copies()
            .remove_if_saved_in(REFERENCE, CLOSED_TASK)
            .unwrap_err();

        assert!(
            matches!(
                &refusal,
                CopyError::CopyChangedSinceTheCheckpoint { task: CLOSED_TASK, reference }
                    if reference == REFERENCE
            ),
            "{change}: {refusal}"
        );
        assert_eq!(
            status_of(&closed_task.copy),
            files_after_the_change,
            "{change}"
        );
    }
}

#[test]
fn copy_that_is_gone_already_needs_no_removal() {
    let closed_task = ClosedTask::with_unfinished_work();
    closed_task.save();
    fs::remove_dir_all(closed_task.directory()).unwrap();

    for what_is_left in ["the record of git", "nothing"] {
        closed_task
            .copies()
            .remove_if_saved_in(REFERENCE, CLOSED_TASK)
            .unwrap();
        assert_eq!(
            closed_task.copies().of_task(CLOSED_TASK).unwrap(),
            None,
            "{what_is_left} was left"
        );
    }
}

#[test]
fn files_are_not_laid_out_over_commits_the_branch_got_since() {
    let closed_task = ClosedTask::with_unfinished_work();
    closed_task.save();
    let next_copy = closed_task.copy_of_the_next_task();
    write(
        &next_copy.directory().join("src/login.txt"),
        "form of the human\n",
    );
    commit_everything(next_copy.directory(), "Commit of the human");

    let refusal = next_copy.lay_out_the_files_of(REFERENCE).unwrap_err();

    assert!(
        matches!(
            &refusal,
            CopyError::BranchMovedSinceTheCheckpoint { reference } if reference == REFERENCE
        ),
        "{refusal}"
    );
    assert_eq!(status_of(&next_copy), "");
    assert_eq!(
        read(&next_copy.directory().join("src/login.txt")),
        "form of the human\n"
    );
}

#[test]
fn copy_on_its_own_branch_may_hand_its_files_over() {
    for closed_task in [
        ClosedTask::with_unfinished_work(),
        ClosedTask::with_everything_committed(),
    ] {
        closed_task
            .copy
            .refuse_files_that_cannot_be_carried_over(BRANCH)
            .unwrap();
    }
}

#[test]
fn copy_off_its_branch_is_refused_with_the_place_it_stands_at() {
    let on_another_branch = ClosedTask::with_unfinished_work();
    git(
        on_another_branch.directory(),
        &["switch", "--quiet", "--create", "experiment"],
    );
    assert_eq!(
        on_another_branch.obstacle(),
        "the working copy stands on branch experiment and not on its own, task/7-fix-login"
    );

    let on_no_branch = ClosedTask::with_unfinished_work();
    git(
        on_no_branch.directory(),
        &["switch", "--quiet", "--detach", "HEAD"],
    );
    assert_eq!(
        on_no_branch.obstacle(),
        "the working copy stands on no branch, its own is task/7-fix-login"
    );
}

#[test]
fn copy_in_the_middle_of_an_operation_is_refused_with_its_name() {
    for operation in ["merge", "rebase"] {
        let closed_task = ClosedTask::with_everything_committed();
        let main_copy = closed_task.repository.main_copy();
        write(&main_copy.join("src/app.txt"), "edit of main\n");
        git(&main_copy, &["add", "src/app.txt"]);
        git(
            &main_copy,
            &["commit", "--quiet", "--message", "Edit in main"],
        );
        stop_git_on_a_conflict(closed_task.directory(), &[operation, "main"]);

        assert_eq!(
            closed_task.obstacle(),
            format!("the working copy is in the middle of `git {operation}`")
        );
    }
}

fn start_a_repository_without_commits_in(directory: &Path) {
    fs::create_dir_all(directory).unwrap();
    git(directory, &["init", "--quiet"]);
    write(&directory.join("library.txt"), "library\n");
}

fn start_a_repository_in(directory: &Path) {
    start_a_repository_without_commits_in(directory);
    commit_everything(directory, "Start the library");
}

#[test]
fn repository_inside_the_copy_is_refused_by_its_path() {
    let without_commits = ClosedTask::with_everything_committed();
    start_a_repository_without_commits_in(&without_commits.directory().join("tools/library"));
    let never_committed = ClosedTask::with_everything_committed();
    start_a_repository_in(&never_committed.directory().join("tools/library"));
    let committed_as_a_link = ClosedTask::with_everything_committed();
    start_a_repository_in(&committed_as_a_link.directory().join("tools/library"));
    commit_everything(committed_as_a_link.directory(), "Add the library");

    for closed_task in [without_commits, never_committed, committed_as_a_link] {
        assert_eq!(
            closed_task.obstacle(),
            "tools/library in the working copy is a git repository of its own, \
             its files are not saved together with the copy"
        );
    }
}

#[test]
fn submodule_is_no_obstacle_until_it_is_changed() {
    let closed_task = ClosedTask::with_everything_committed();
    let library = closed_task.repository.root().join("library");
    start_a_repository_in(&library);
    let directory = closed_task.directory();
    git(
        directory,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "--quiet",
            "add",
            library.to_str().unwrap(),
            "library",
        ],
    );
    git(
        directory,
        &["commit", "--quiet", "--message", "Add the submodule"],
    );

    closed_task
        .copy
        .refuse_files_that_cannot_be_carried_over(BRANCH)
        .unwrap();

    write(&directory.join("library/library.txt"), "edited in place\n");
    assert!(
        closed_task
            .obstacle()
            .starts_with("library in the working copy is a git repository of its own")
    );
}
