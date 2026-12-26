mod demo_repository;

use std::fs;

use artel_worktree::{CopyError, UncommittedChanges};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, commit_everything, git, read, stop_git_on_a_conflict, write,
};

const TASK: u64 = 7;
const BRANCH: &str = "feature/login";

fn repository_with_a_finished_branch() -> DemoRepository {
    let repository = DemoRepository::with_paths_outside_git();
    commit_on_the_branch(&repository, "src/login.txt", "work done before the task\n");
    repository
}

fn commit_on_the_branch(repository: &DemoRepository, file: &str, contents: &str) {
    let main_copy = repository.main_copy();
    git(&main_copy, &["switch", "--quiet", "--create", BRANCH]);
    write(&main_copy.join(file), contents);
    git(&main_copy, &["add", "--", file]);
    git(
        &main_copy,
        &["commit", "--quiet", "--message", "Change the login"],
    );
    git(&main_copy, &["switch", "--quiet", "main"]);
}

fn tip_of_the_branch(repository: &DemoRepository) -> String {
    git(
        &repository.main_copy(),
        &["rev-parse", "refs/heads/feature/login"],
    )
}

fn branches(repository: &DemoRepository) -> String {
    git(
        &repository.main_copy(),
        &["for-each-ref", "--format=%(refname)", "refs/heads"],
    )
}

fn publish_the_main_branch(repository: &DemoRepository) {
    let main_copy = repository.main_copy();
    let remote = repository.root().join("remote.git");
    let remote = remote.to_str().unwrap();
    git(
        &repository.root(),
        &["init", "--quiet", "--bare", "--initial-branch=main", remote],
    );
    git(&main_copy, &["remote", "add", "origin", remote]);
    git(&main_copy, &["push", "--quiet", "origin", "main"]);
    git(&main_copy, &["fetch", "--quiet", "origin"]);
}

fn assert_no_copy_was_left(repository: &DemoRepository) {
    assert!(repository.copies("").list().unwrap().is_empty());
    assert!(!repository.copies_root().join("demo-7").exists());
}

#[test]
fn copy_stands_on_the_tip_of_the_branch_and_does_not_move_it() {
    let repository = repository_with_a_finished_branch();
    let branches_before = branches(&repository);
    let tip_before = tip_of_the_branch(&repository);

    let copy = repository
        .copies("")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap();

    assert_eq!(copy.directory(), repository.copies_root().join("demo-7"));
    assert_eq!(copy.branch(), Some(BRANCH));
    assert_eq!(
        git(copy.directory(), &["symbolic-ref", "HEAD"]),
        "refs/heads/feature/login"
    );
    assert_eq!(copy.head_commit().unwrap(), tip_before);
    assert_eq!(
        read(&copy.directory().join("src/login.txt")),
        "work done before the task\n"
    );
    assert!(copy.uncommitted_files().unwrap().is_empty());
    assert_eq!(tip_of_the_branch(&repository), tip_before);
    assert_eq!(branches(&repository), branches_before);
    assert_eq!(
        repository.copies("").of_task(TASK).unwrap().as_ref(),
        Some(&copy)
    );
}

#[test]
fn tag_with_the_name_of_the_branch_is_not_taken_for_it() {
    let repository = repository_with_a_finished_branch();
    git(&repository.main_copy(), &["tag", BRANCH, "main"]);

    let copy = repository
        .copies("")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap();

    assert_eq!(
        git(copy.directory(), &["symbolic-ref", "HEAD"]),
        "refs/heads/feature/login"
    );
    assert_eq!(copy.head_commit().unwrap(), tip_of_the_branch(&repository));
    assert!(copy.uncommitted_files().unwrap().is_empty());
}

#[test]
fn name_that_is_not_a_local_branch_is_refused_and_no_branch_appears() {
    let repository = repository_with_a_finished_branch();
    publish_the_main_branch(&repository);
    let main_copy = repository.main_copy();
    git(&main_copy, &["tag", "v1"]);
    git(
        &main_copy,
        &["push", "--quiet", "origin", "main:only-on-the-remote"],
    );
    git(&main_copy, &["fetch", "--quiet", "origin"]);
    let branches_before = branches(&repository);

    for name in [
        "no-such-branch",
        "v1",
        "only-on-the-remote",
        "origin/main",
        "refs/heads/feature/login",
        "feature",
        "feature/login^",
        "@{-1}",
        "-",
        "*",
        "",
    ] {
        let refusal = repository
            .copies("")
            .create_on_existing_branch(TASK, name)
            .unwrap_err();
        assert!(
            matches!(&refusal, CopyError::NoSuchLocalBranch { branch } if branch == name),
            "`{name}`: {refusal}"
        );
    }

    assert_eq!(branches(&repository), branches_before);
    assert_no_copy_was_left(&repository);
}

#[test]
fn branch_open_in_another_directory_is_refused_with_that_directory() {
    let repository = repository_with_a_finished_branch();
    let main_copy = repository.main_copy();
    let copies = repository.copies("base = \"main\"");
    let copy_of_an_earlier_task = copies.create_on_existing_branch(3, BRANCH).unwrap();

    let refusal_beside_a_copy = copies.create_on_existing_branch(TASK, BRANCH).unwrap_err();
    copies.remove(3, UncommittedChanges::Keep).unwrap();
    git(&main_copy, &["switch", "--quiet", BRANCH]);
    let refusal_beside_the_main_copy = copies.create_on_existing_branch(TASK, BRANCH).unwrap_err();

    for (refusal, directory_with_the_branch) in [
        (refusal_beside_a_copy, copy_of_an_earlier_task.directory()),
        (refusal_beside_the_main_copy, main_copy.as_path()),
    ] {
        assert!(
            matches!(
                &refusal,
                CopyError::BranchOpenElsewhere { branch, directory }
                    if branch == BRANCH && directory == directory_with_the_branch
            ),
            "{refusal}"
        );
    }
    assert_no_copy_was_left(&repository);
}

#[test]
fn branch_held_only_by_the_copy_to_be_replaced_is_fit_for_the_next_one() {
    let repository = repository_with_a_finished_branch();
    let main_copy = repository.main_copy();
    let copies = repository.copies("base = \"main\"");
    let copy_to_be_replaced = copies.create_on_existing_branch(3, BRANCH).unwrap();
    let copy_of_another_task = copies.create(4, "Another task").unwrap();

    let beside_the_replaced_copy =
        copies.refuse_a_branch_unfit_for_a_copy(BRANCH, Some(&copy_to_be_replaced));
    let beside_a_copy_that_stays =
        copies.refuse_a_branch_unfit_for_a_copy(BRANCH, Some(&copy_of_another_task));
    let main_branch = copies.refuse_a_branch_unfit_for_a_copy("main", Some(&copy_to_be_replaced));
    git(
        copy_to_be_replaced.directory(),
        &["switch", "--quiet", "--detach"],
    );
    git(&main_copy, &["switch", "--quiet", BRANCH]);
    let beside_the_main_copy =
        copies.refuse_a_branch_unfit_for_a_copy(BRANCH, Some(&copy_to_be_replaced));

    assert!(beside_the_replaced_copy.is_ok());
    for (refusal, directory_with_the_branch) in [
        (beside_a_copy_that_stays, copy_to_be_replaced.directory()),
        (beside_the_main_copy, main_copy.as_path()),
    ] {
        let refusal = refusal.unwrap_err();
        assert!(
            matches!(
                &refusal,
                CopyError::BranchOpenElsewhere { branch, directory }
                    if branch == BRANCH && directory == directory_with_the_branch
            ),
            "{refusal}"
        );
    }
    assert!(matches!(
        main_branch.unwrap_err(),
        CopyError::MainBranchNotForTasks { .. }
    ));
}

#[test]
fn branch_in_the_middle_of_a_rebase_elsewhere_is_refused_by_git() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    commit_on_the_branch(&repository, "src/app.txt", "app of the branch\n");
    write(&main_copy.join("src/app.txt"), "app of the main branch\n");
    commit_everything(&main_copy, "Change the app");
    git(&main_copy, &["switch", "--quiet", BRANCH]);
    stop_git_on_a_conflict(&main_copy, &["rebase", "--quiet", "main"]);

    let refusal = repository
        .copies("base = \"main\"")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap_err();

    let CopyError::GitFailed { output, .. } = &refusal else {
        panic!("{refusal}");
    };
    assert!(output.contains(main_copy.to_str().unwrap()), "{refusal}");
    assert_no_copy_was_left(&repository);
}

#[test]
fn main_branch_is_refused_under_its_local_name_too() {
    let repository = repository_with_a_finished_branch();
    publish_the_main_branch(&repository);
    git(
        &repository.main_copy(),
        &["switch", "--quiet", "--create", "own-work"],
    );

    for (worktree_section, main_branch) in [
        ("base = \"main\"", "main"),
        ("base = \"origin/main\"", "main"),
        ("", "own-work"),
    ] {
        let refusal = repository
            .copies(worktree_section)
            .create_on_existing_branch(TASK, main_branch)
            .unwrap_err();
        assert!(
            matches!(&refusal, CopyError::MainBranchNotForTasks { branch } if branch == main_branch),
            "`{worktree_section}`: {refusal}"
        );
    }

    assert_no_copy_was_left(&repository);
}

#[test]
fn branch_that_only_tracks_the_main_branch_is_not_the_main_branch() {
    let repository = DemoRepository::new();
    publish_the_main_branch(&repository);
    git(
        &repository.main_copy(),
        &["branch", "--quiet", "--track", BRANCH, "origin/main"],
    );

    let copy = repository
        .copies("base = \"origin/main\"")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap();

    assert_eq!(copy.branch(), Some(BRANCH));
}

#[test]
fn project_that_starts_from_a_tag_has_no_main_branch_to_refuse() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    git(&main_copy, &["tag", "v1"]);
    git(&main_copy, &["branch", "--quiet", "v1"]);

    let copy = repository
        .copies("base = \"refs/tags/v1\"")
        .create_on_existing_branch(TASK, "v1")
        .unwrap();

    assert_eq!(copy.branch(), Some("v1"));
}

#[test]
fn paths_outside_git_are_placed_into_the_copy() {
    let repository = repository_with_a_finished_branch();

    let copy = repository
        .copies(PATHS_OUTSIDE_GIT)
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap();

    assert_eq!(
        fs::read_link(copy.directory().join("vendor-cache")).unwrap(),
        repository.main_copy().join("vendor-cache")
    );
    assert_eq!(
        read(&copy.directory().join("settings/local.toml")),
        "token = \"local\"\n"
    );
    assert!(copy.uncommitted_files().unwrap().is_empty());
}

#[test]
fn path_tracked_on_the_branch_is_refused_though_the_main_branch_does_not_track_it() {
    let repository = DemoRepository::new();
    commit_on_the_branch(&repository, "notes.txt", "notes of the branch\n");
    write(&repository.main_copy().join("notes.txt"), "own notes\n");

    let refusal = repository
        .copies("copy = [\"notes.txt\"]")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap_err();

    assert!(
        matches!(&refusal, CopyError::PathTrackedByRepository { key: "copy", path } if path == "notes.txt"),
        "{refusal}"
    );
    assert_no_copy_was_left(&repository);
}

#[test]
fn path_tracked_only_on_the_main_branch_is_placed_into_the_copy() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    git(&main_copy, &["branch", "--quiet", BRANCH]);
    write(&main_copy.join("notes.txt"), "notes of the main branch\n");
    commit_everything(&main_copy, "Add the notes");

    let copy = repository
        .copies("copy = [\"notes.txt\"]")
        .create_on_existing_branch(TASK, BRANCH)
        .unwrap();

    assert_eq!(
        read(&copy.directory().join("notes.txt")),
        "notes of the main branch\n"
    );
}

#[test]
fn removed_copy_frees_the_branch_for_the_next_one() {
    let repository = repository_with_a_finished_branch();
    let copies = repository.copies("");
    let earlier_copy = copies.create_on_existing_branch(3, BRANCH).unwrap();
    write(&earlier_copy.directory().join("src/more.txt"), "more\n");
    let tip = commit_everything(earlier_copy.directory(), "Add more");

    copies.remove(3, UncommittedChanges::Keep).unwrap();
    let copy = copies.create_on_existing_branch(TASK, BRANCH).unwrap();

    assert_eq!(copy.head_commit().unwrap(), tip);
    assert!(!earlier_copy.directory().exists());
}
