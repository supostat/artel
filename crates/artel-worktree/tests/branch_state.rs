mod demo_repository;

use std::fs;
use std::path::Path;
use std::process::Command;

use artel_worktree::{
    BranchCommit, BranchState, CopyError, TaskCopy, UncommittedChanges, UnfinishedOperation,
};
use demo_repository::{DemoRepository, PATHS_OUTSIDE_GIT, commit_everything, git, write};

const TASK: u64 = 7;
const BRANCH: &str = "task/7-fix-login";

struct CopyOfTheTask {
    repository: DemoRepository,
    copy: TaskCopy,
    base: String,
}

impl CopyOfTheTask {
    fn new() -> Self {
        Self::in_repository(DemoRepository::new(), "")
    }

    fn in_repository(repository: DemoRepository, worktree_section: &str) -> Self {
        let copy = repository
            .copies(worktree_section)
            .create(TASK, "Fix login")
            .unwrap();
        let base = copy.head_commit().unwrap();
        Self {
            repository,
            copy,
            base,
        }
    }

    fn directory(&self) -> &Path {
        self.copy.directory()
    }

    fn write(&self, file: &str, contents: &str) {
        write(&self.directory().join(file), contents);
    }

    fn git(&self, arguments: &[&str]) -> String {
        git(self.directory(), arguments)
    }

    fn stop_git_on_a_conflict(&self, arguments: &[&str]) {
        let ended = Command::new("git")
            .arg("-C")
            .arg(self.directory())
            .args([
                "-c",
                "user.name=Agent",
                "-c",
                "user.email=agent@example.com",
            ])
            .args(arguments)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(!ended.status.success(), "git {arguments:?} met no conflict");
    }

    fn commit_on_another_branch(&self, branch: &str, contents_of_the_file: &str) -> String {
        self.git(&["switch", "--quiet", "--create", branch, &self.base]);
        self.write("src/app.txt", contents_of_the_file);
        let commit = commit_everything(self.directory(), &format!("Edit on {branch}"));
        self.git(&["switch", "--quiet", BRANCH]);
        commit
    }

    fn state(&self) -> BranchState {
        self.copy.branch_state(BRANCH, &self.base).unwrap()
    }

    fn unfinished_operation(&self) -> Option<UnfinishedOperation> {
        self.state().unfinished_operation
    }
}

#[test]
fn untouched_copy_stands_on_its_branch_with_nothing_to_commit() {
    let task = CopyOfTheTask::new();

    assert_eq!(
        task.state(),
        BranchState {
            current_branch: Some(BRANCH.to_owned()),
            unfinished_operation: None,
            uncommitted_files: Vec::new(),
            commits: Vec::new(),
        }
    );
}

#[test]
fn commits_of_the_branch_are_named_with_author_and_subject_from_the_first_one() {
    let task = CopyOfTheTask::new();
    task.write("src/app.txt", "second version\n");
    let first = commit_everything(task.directory(), "Rewrite the app\n\nWith a body.");
    task.write("notes.txt", "notes\n");
    let second = commit_everything(task.directory(), "Add the notes");

    let state = task.state();

    assert_eq!(
        state.commits,
        [
            BranchCommit {
                commit: first,
                author: "Demo Author".to_owned(),
                subject: "Rewrite the app".to_owned(),
            },
            BranchCommit {
                commit: second,
                author: "Demo Author".to_owned(),
                subject: "Add the notes".to_owned(),
            },
        ]
    );
    assert!(state.uncommitted_files.is_empty());
}

#[test]
fn staged_edited_removed_and_new_files_are_uncommitted() {
    let task = CopyOfTheTask::new();
    task.write("src/staged.txt", "staged\n");
    task.git(&["add", "src/staged.txt"]);
    task.write("src/app.txt", "edited\n");
    fs::remove_file(task.directory().join("README.md")).unwrap();
    task.write("заметка о входе.txt", "new\n");
    task.write("drafts/one.txt", "one\n");
    task.write("drafts/two.txt", "two\n");

    assert_eq!(
        task.state().uncommitted_files,
        [
            "README.md",
            "src/app.txt",
            "src/staged.txt",
            "drafts/",
            "заметка о входе.txt"
        ]
    );
}

#[test]
fn staged_rename_names_both_files() {
    let task = CopyOfTheTask::new();
    task.git(&["mv", "README.md", "ABOUT.md"]);

    assert_eq!(task.state().uncommitted_files, ["ABOUT.md", "README.md"]);
}

#[test]
fn edit_of_the_same_length_right_after_the_commit_is_uncommitted() {
    let task = CopyOfTheTask::new();
    task.write("src/app.txt", "aaaa\n");
    commit_everything(task.directory(), "Rewrite the app");
    task.write("src/app.txt", "bbbb\n");

    assert_eq!(task.state().uncommitted_files, ["src/app.txt"]);
}

#[test]
fn files_hidden_from_git_by_a_flag_are_uncommitted_and_keep_their_flags() {
    let task = CopyOfTheTask::new();
    task.git(&["update-index", "--assume-unchanged", "README.md"]);
    task.git(&["update-index", "--skip-worktree", "src/app.txt"]);
    task.write("README.md", "edited\n");
    task.write("src/app.txt", "edited\n");
    assert_eq!(task.git(&["status", "--porcelain"]), "");

    assert_eq!(task.state().uncommitted_files, ["README.md", "src/app.txt"]);
    assert_eq!(task.git(&["status", "--porcelain"]), "");
}

#[test]
fn ignored_shared_and_copied_paths_are_not_uncommitted() {
    let task =
        CopyOfTheTask::in_repository(DemoRepository::with_paths_outside_git(), PATHS_OUTSIDE_GIT);
    task.write("debug.log", "noise\n");
    task.write("settings/local.toml", "token = \"changed\"\n");

    assert!(task.state().uncommitted_files.is_empty());
}

#[test]
fn another_branch_is_named_while_the_commits_stay_those_of_the_task() {
    let task = CopyOfTheTask::new();
    task.write("src/app.txt", "second version\n");
    let commit_of_the_task = commit_everything(task.directory(), "Rewrite the app");
    task.git(&["switch", "--quiet", "--create", "experiment"]);
    task.write("notes.txt", "notes\n");
    commit_everything(task.directory(), "Try something else");

    let state = task.state();

    assert_eq!(state.current_branch.as_deref(), Some("experiment"));
    let commits: Vec<&str> = state
        .commits
        .iter()
        .map(|commit| commit.commit.as_str())
        .collect();
    assert_eq!(commits, [commit_of_the_task]);
}

#[test]
fn head_without_a_branch_has_no_current_branch() {
    let task = CopyOfTheTask::new();
    task.git(&["switch", "--quiet", "--detach"]);

    assert_eq!(task.state().current_branch, None);
}

#[test]
fn branch_renamed_by_the_agent_has_no_commits_under_its_first_name() {
    let task = CopyOfTheTask::new();
    task.write("notes.txt", "notes\n");
    commit_everything(task.directory(), "Add the notes");
    task.git(&["branch", "--move", BRANCH, "renamed"]);

    let state = task.state();

    assert_eq!(state.current_branch.as_deref(), Some("renamed"));
    assert!(state.commits.is_empty());
}

#[test]
fn rebase_stopped_on_a_conflict_is_unfinished_until_it_is_aborted() {
    let task = CopyOfTheTask::new();
    task.commit_on_another_branch("other", "theirs\n");
    task.write("src/app.txt", "ours\n");
    commit_everything(task.directory(), "Rewrite the app");

    task.stop_git_on_a_conflict(&["rebase", "other"]);
    let state = task.state();
    task.git(&["rebase", "--abort"]);

    assert_eq!(
        state.unfinished_operation,
        Some(UnfinishedOperation::Rebase)
    );
    assert_eq!(state.current_branch, None);
    assert_eq!(state.uncommitted_files, ["src/app.txt"]);
    assert_eq!(state.commits.len(), 1);
    assert_eq!(task.unfinished_operation(), None);
}

#[test]
fn rebase_through_patches_is_told_from_an_unfinished_series_of_patches() {
    let task = CopyOfTheTask::new();
    let other_commit = task.commit_on_another_branch("other", "theirs\n");
    let patch = task.git(&["format-patch", "-1", "--stdout", &other_commit]);
    let patch_file = task.repository.root().join("other.patch");
    write(&patch_file, &format!("{patch}\n"));
    task.write("src/app.txt", "ours\n");
    commit_everything(task.directory(), "Rewrite the app");

    task.stop_git_on_a_conflict(&["rebase", "--apply", "other"]);
    let during_the_rebase = task.unfinished_operation();
    task.git(&["rebase", "--abort"]);
    task.stop_git_on_a_conflict(&["am", patch_file.to_str().unwrap()]);
    let during_the_patches = task.unfinished_operation();

    assert_eq!(during_the_rebase, Some(UnfinishedOperation::Rebase));
    assert_eq!(during_the_patches, Some(UnfinishedOperation::PatchSeries));
}

#[test]
fn merge_cherry_pick_and_revert_stopped_on_a_conflict_are_unfinished() {
    let task = CopyOfTheTask::new();
    let other_commit = task.commit_on_another_branch("other", "theirs\n");
    task.write("src/app.txt", "ours\n");
    let own_commit = commit_everything(task.directory(), "Rewrite the app");
    task.write("src/app.txt", "ours again\n");
    commit_everything(task.directory(), "Rewrite the app again");

    for (command, conflicting, operation) in [
        ("merge", "other", UnfinishedOperation::Merge),
        (
            "cherry-pick",
            other_commit.as_str(),
            UnfinishedOperation::CherryPick,
        ),
        ("revert", own_commit.as_str(), UnfinishedOperation::Revert),
    ] {
        task.stop_git_on_a_conflict(&[command, conflicting]);
        let during_the_operation = task.unfinished_operation();
        task.git(&[command, "--abort"]);

        assert_eq!(during_the_operation, Some(operation));
        assert_eq!(operation.git_command(), command);
        assert_eq!(task.unfinished_operation(), None);
    }
}

#[test]
fn series_of_picked_commits_is_unfinished_after_its_conflict_is_committed() {
    let task = CopyOfTheTask::new();
    let first = task.commit_on_another_branch("first", "first\n");
    let second = task.commit_on_another_branch("second", "second\n");
    task.write("src/app.txt", "ours\n");
    commit_everything(task.directory(), "Rewrite the app");

    task.stop_git_on_a_conflict(&["cherry-pick", &first, &second]);
    task.write("src/app.txt", "resolved\n");
    commit_everything(task.directory(), "Resolve the first one");

    assert_eq!(
        task.unfinished_operation(),
        Some(UnfinishedOperation::CherryPick)
    );
}

#[test]
fn bisect_is_unfinished_until_it_is_reset() {
    let task = CopyOfTheTask::new();
    task.git(&["bisect", "start"]);
    let during_the_bisect = task.unfinished_operation();
    task.git(&["bisect", "reset"]);

    assert_eq!(during_the_bisect, Some(UnfinishedOperation::Bisect));
    assert_eq!(task.unfinished_operation(), None);
}

#[test]
fn copy_with_a_change_hidden_by_a_flag_is_not_removed_without_a_confirmation() {
    let task = CopyOfTheTask::new();
    task.git(&["update-index", "--assume-unchanged", "README.md"]);
    task.write("README.md", "edited\n");

    let refusal = task
        .repository
        .copies("")
        .remove(TASK, UncommittedChanges::Keep)
        .unwrap_err();

    assert!(
        matches!(refusal, CopyError::UncommittedChanges { task: TASK }),
        "{refusal}"
    );
    assert!(task.directory().exists());
}
