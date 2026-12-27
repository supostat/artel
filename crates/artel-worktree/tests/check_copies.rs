mod demo_repository;

use std::fs;
use std::path::PathBuf;

use artel_worktree::{CopyError, ProjectCopies};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, PROJECT, commit_everything, git, read, settings_of, write,
};

const FILES_OF_GIT: [&str; 4] = [
    ".git/config",
    ".git/HEAD",
    ".git/index",
    ".git/info/exclude",
];

#[derive(Debug, PartialEq)]
struct TracesInTheRepository {
    files_of_git: Vec<Vec<u8>>,
    references: String,
    worktrees: String,
    has_records_of_worktrees: bool,
    status: String,
}

fn traces_in(repository: &DemoRepository) -> TracesInTheRepository {
    let main_copy = repository.main_copy();
    let status = git(&main_copy, &["status", "--porcelain"]);
    TracesInTheRepository {
        files_of_git: FILES_OF_GIT
            .iter()
            .map(|file| fs::read(main_copy.join(file)).unwrap())
            .collect(),
        references: git(&main_copy, &["for-each-ref"]),
        worktrees: git(&main_copy, &["worktree", "list", "--porcelain"]),
        has_records_of_worktrees: main_copy.join(".git/worktrees").exists(),
        status,
    }
}

fn head_of(repository: &DemoRepository) -> String {
    git(&repository.main_copy(), &["rev-parse", "HEAD"])
}

fn created_copy(repository: &DemoRepository, copies: &ProjectCopies, name: &str) -> PathBuf {
    let directory = copies.directory_of_the_check(name).unwrap();
    copies
        .create_for_the_check(&directory, &head_of(repository))
        .unwrap();
    directory
}

#[test]
fn both_copies_hold_the_checked_commit_without_a_branch_and_are_not_listed_as_copies_of_tasks() {
    let repository = DemoRepository::with_paths_outside_git();
    let copies = repository.copies(PATHS_OUTSIDE_GIT);
    let checked_commit = head_of(&repository);
    let first = copies.directory_of_the_check("first").unwrap();
    let second = copies.directory_of_the_check("second").unwrap();

    copies
        .create_for_the_check(&first, &checked_commit)
        .unwrap();
    git(
        &repository.main_copy(),
        &["commit", "--quiet", "--allow-empty", "--message", "Go on"],
    );
    copies
        .create_for_the_check(&second, &checked_commit)
        .unwrap();

    assert_eq!(first, repository.copies_root().join("demo-check-first"));
    assert_eq!(second, repository.copies_root().join("demo-check-second"));
    for directory in [&first, &second] {
        assert_eq!(git(directory, &["rev-parse", "HEAD"]), checked_commit);
        assert_eq!(git(directory, &["branch", "--show-current"]), "");
        assert_eq!(read(&directory.join("src/app.txt")), "first version\n");
        assert_eq!(
            fs::read_link(directory.join("vendor-cache")).unwrap(),
            repository.main_copy().join("vendor-cache")
        );
        assert_eq!(
            read(&directory.join("settings/local.toml")),
            "token = \"local\"\n"
        );
    }
    assert!(copies.list().unwrap().is_empty());
}

#[test]
fn a_removed_copy_leaves_no_trace_whatever_was_done_in_it() {
    let repository = DemoRepository::with_paths_outside_git();
    let traces_before = traces_in(&repository);
    let copies = repository.copies(PATHS_OUTSIDE_GIT);

    let first = created_copy(&repository, &copies, "first");
    let second = created_copy(&repository, &copies, "second");
    write(&first.join("src/app.txt"), "changed by a command\n");
    commit_everything(&first, "Commit of a command");
    write(&first.join("target/output.txt"), "built\n");
    git(&second, &["worktree", "lock", second.to_str().unwrap()]);
    copies.remove_after_the_check(&first).unwrap();
    copies.remove_after_the_check(&second).unwrap();

    assert!(!first.exists());
    assert!(!second.exists());
    assert_eq!(traces_in(&repository), traces_before);
    assert_eq!(
        read(
            &repository
                .main_copy()
                .join("vendor-cache/package/index.txt")
        ),
        "cached package\n",
        "the shared directory itself stays"
    );
}

#[test]
fn paths_git_does_not_ignore_are_not_written_into_the_exclusions_of_the_repository() {
    let repository = DemoRepository::with_paths_outside_git();
    let exclusions_before = read(&repository.main_copy().join(".git/info/exclude"));
    let copies = repository.copies(PATHS_OUTSIDE_GIT);

    created_copy(&repository, &copies, "first");

    assert_eq!(
        read(&repository.main_copy().join(".git/info/exclude")),
        exclusions_before
    );
}

#[test]
fn a_copy_that_lost_its_link_to_the_repository_is_removed_too() {
    let repository = DemoRepository::new();
    let traces_before = traces_in(&repository);
    let copies = repository.copies("");
    let directory = created_copy(&repository, &copies, "first");
    fs::remove_file(directory.join(".git")).unwrap();

    copies.remove_after_the_check(&directory).unwrap();

    assert!(!directory.exists());
    assert_eq!(traces_in(&repository), traces_before);
}

#[test]
fn a_copy_that_is_gone_or_was_never_made_is_removed_without_a_failure() {
    let repository = DemoRepository::new();
    let traces_before = traces_in(&repository);
    let copies = repository.copies("");
    let gone = created_copy(&repository, &copies, "first");
    fs::remove_dir_all(&gone).unwrap();
    let never_made = copies.directory_of_the_check("second").unwrap();

    copies.remove_after_the_check(&gone).unwrap();
    copies.remove_after_the_check(&never_made).unwrap();

    assert_eq!(traces_in(&repository), traces_before);
}

#[test]
fn a_copy_left_by_an_earlier_check_gives_way_to_the_new_one() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let left = created_copy(&repository, &copies, "first");
    write(&left.join("left.txt"), "left by an earlier check\n");

    let created = created_copy(&repository, &copies, "first");

    assert_eq!(created, left);
    assert!(!created.join("left.txt").exists());
    assert_eq!(read(&created.join("README.md")), "Demo\n");
}

#[test]
fn what_the_human_keeps_in_the_place_of_a_copy_is_not_touched() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let directory = copies.directory_of_the_check("first").unwrap();
    let worktree_of_the_human = copies.directory_of_the_check("second").unwrap();
    write(&directory.join("notes.txt"), "mine\n");
    git(
        &repository.main_copy(),
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "mine",
            worktree_of_the_human.to_str().unwrap(),
        ],
    );
    write(&worktree_of_the_human.join("notes.txt"), "mine too\n");

    let refusals = [&directory, &worktree_of_the_human].map(|occupied| {
        copies
            .create_for_the_check(occupied, &head_of(&repository))
            .unwrap_err()
    });
    copies.remove_after_the_check(&directory).unwrap();

    assert!(
        matches!(
            &refusals,
            [
                CopyError::GitFailed { .. },
                CopyError::PlaceOfTheCheckTaken { directory },
            ] if *directory == worktree_of_the_human
        ),
        "{refusals:?}"
    );
    assert!(!copies.holds_a_copy_of_the_check(&directory).unwrap());
    assert_eq!(read(&directory.join("notes.txt")), "mine\n");
    assert_eq!(read(&worktree_of_the_human.join("notes.txt")), "mine too\n");
}

#[test]
fn files_of_the_draft_are_copied_when_the_project_has_no_settings() {
    let repository = DemoRepository::with_paths_outside_git();
    let copies = repository
        .copies("")
        .with_files_to_copy(vec!["settings/local.toml".to_owned()]);

    let directory = created_copy(&repository, &copies, "first");

    assert_eq!(
        read(&directory.join("settings/local.toml")),
        "token = \"local\"\n"
    );
    assert!(!directory.join("vendor-cache").exists());
}

#[test]
fn copies_inside_the_repository_are_refused_like_the_copies_of_tasks() {
    let repository = DemoRepository::new();
    let copies = ProjectCopies::new(
        PROJECT,
        repository.main_copy(),
        repository.main_copy().join("copies"),
        settings_of(""),
    );
    let directory = copies.directory_of_the_check("first").unwrap();

    let refusal = copies
        .create_for_the_check(&directory, &head_of(&repository))
        .unwrap_err();

    assert!(
        matches!(refusal, CopyError::CopiesInsideRepository { .. }),
        "{refusal:?}"
    );
    assert!(!directory.exists());
}
