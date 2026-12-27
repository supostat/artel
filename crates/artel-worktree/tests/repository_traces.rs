mod demo_repository;

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use artel_worktree::{
    BranchSync, Checkpoint, ProjectCopies, SyncMethod, SyncOutcome, TaskCopy, UncommittedChanges,
};
use demo_repository::{
    DemoRepository, NeverStopped, PROJECT, commit_everything, environment_with_the_path, git, read,
    settings_of, write,
};

const TASK: u64 = 7;
const TITLE: &str = "Fix login";
const BRANCH: &str = "task/7-fix-login";
const PRODUCT_NAME: &str = "artel";

const WHOLE_SECTION: &str = r#"
base = "origin/main"
setup = ["echo prepared > prepared.log"]
teardown = ["rm prepared.log"]
share = ["vendor-cache"]
copy = ["settings/local.toml"]
"#;

fn repository_with_a_remote_and_a_hook() -> DemoRepository {
    let repository = DemoRepository::with_paths_outside_git();
    let main_copy = repository.main_copy();
    let remote = repository.root().join("remote.git");
    git(
        &repository.root(),
        &["init", "--quiet", "--bare", remote.to_str().unwrap()],
    );
    git(
        &main_copy,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&main_copy, &["push", "--quiet", "origin", "main"]);
    git(&main_copy, &["fetch", "--quiet", "origin"]);
    move_the_main_branch_ahead(&repository);
    let hook = main_copy.join(".git/hooks/pre-commit");
    write(&hook, "#!/bin/sh\nexit 0\n");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    repository
}

fn move_the_main_branch_ahead(repository: &DemoRepository) {
    let main_copy = repository.main_copy();
    for (file, contents) in [
        ("src/other.txt", "work of another person\n"),
        ("src/app.txt", "app of another person\n"),
    ] {
        write(&main_copy.join(file), contents);
        git(&main_copy, &["add", "--", file]);
        let message = format!("Change {file}");
        git(&main_copy, &["commit", "--quiet", "--message", &message]);
    }
}

fn contents_of_files_under(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut contents = BTreeMap::new();
    let mut directories_to_read = vec![directory.to_owned()];
    while let Some(directory_to_read) = directories_to_read.pop() {
        for entry in fs::read_dir(&directory_to_read).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().unwrap() == ".git" {
                continue;
            }
            if path.is_dir() {
                directories_to_read.push(path);
            } else {
                contents.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    contents
}

fn work_until_the_removal(repository: &DemoRepository) -> (ProjectCopies, TaskCopy) {
    let settings = settings_of(WHOLE_SECTION);
    let copies = ProjectCopies::new(
        PROJECT,
        repository.main_copy(),
        repository.copies_root(),
        settings.clone(),
    );
    let copy = copies.create(TASK, TITLE).unwrap();
    assert!(
        copy.run_script(
            settings.setup(),
            &environment_with_the_path(),
            &NeverStopped
        )
        .unwrap()
        .succeeded()
    );
    copy.save_checkpoint(Checkpoint::BeforeTurn { turn: 1 })
        .unwrap();
    write(&copy.directory().join("src/app.txt"), "work of the agent\n");
    commit_everything(copy.directory(), "Change the app");
    write(&copy.directory().join("scratch.txt"), "left uncommitted\n");
    copy.restore(Checkpoint::BeforeTurn { turn: 1 }, 41, BRANCH)
        .unwrap();
    copy.restore(Checkpoint::BeforeRestore { event: 41 }, 45, BRANCH)
        .unwrap();
    fs::remove_file(copy.directory().join("scratch.txt")).unwrap();
    synchronize_with_a_conflict_and_without_one(&copy);
    assert!(
        copy.run_script(
            settings.teardown(),
            &environment_with_the_path(),
            &NeverStopped
        )
        .unwrap()
        .succeeded()
    );
    (copies, copy)
}

fn synchronize_with_a_conflict_and_without_one(copy: &TaskCopy) {
    let conflicting = BranchSync::new(copy, BRANCH, 50)
        .run(SyncMethod::Merge, "main", &NeverStopped)
        .unwrap();
    assert!(
        matches!(conflicting, SyncOutcome::Undone(_)),
        "{conflicting:#?}"
    );
    let clean = BranchSync::new(copy, BRANCH, 54)
        .run(SyncMethod::Rebase, "main^", &NeverStopped)
        .unwrap();
    assert!(
        matches!(clean, SyncOutcome::Synchronized { .. }),
        "{clean:#?}"
    );
}

#[test]
fn main_copy_stays_clean_and_keeps_its_files_config_and_hooks() {
    let repository = repository_with_a_remote_and_a_hook();
    let main_copy = repository.main_copy();
    let files_before = contents_of_files_under(&main_copy);
    let config_before = fs::read(main_copy.join(".git/config")).unwrap();
    let hooks_before = contents_of_files_under(&main_copy.join(".git/hooks"));
    let commit_before = git(&main_copy, &["rev-parse", "HEAD"]);
    let branch_before = git(&main_copy, &["symbolic-ref", "HEAD"]);

    let (copies, _) = work_until_the_removal(&repository);
    copies.remove(TASK, UncommittedChanges::Discard).unwrap();

    assert_eq!(
        git(
            &main_copy,
            &["status", "--porcelain", "--untracked-files=all"]
        ),
        ""
    );
    assert_eq!(contents_of_files_under(&main_copy), files_before);
    assert_eq!(
        fs::read(main_copy.join(".git/config")).unwrap(),
        config_before
    );
    assert_eq!(
        contents_of_files_under(&main_copy.join(".git/hooks")),
        hooks_before
    );
    assert_eq!(git(&main_copy, &["rev-parse", "HEAD"]), commit_before);
    assert_eq!(git(&main_copy, &["symbolic-ref", "HEAD"]), branch_before);
}

#[test]
fn copy_on_an_existing_branch_leaves_the_main_copy_its_config_and_the_references_alone() {
    let repository = repository_with_a_remote_and_a_hook();
    let main_copy = repository.main_copy();
    git(
        &main_copy,
        &[
            "branch",
            "--quiet",
            "--no-track",
            "feature/login",
            "origin/main",
        ],
    );
    let files_before = contents_of_files_under(&main_copy);
    let config_before = fs::read(main_copy.join(".git/config")).unwrap();
    let hooks_before = contents_of_files_under(&main_copy.join(".git/hooks"));
    let references_before = git(&main_copy, &["for-each-ref"]);
    let branch_before = git(&main_copy, &["symbolic-ref", "HEAD"]);
    let copies = repository.copies(WHOLE_SECTION);

    copies
        .create_on_existing_branch(TASK, "feature/login")
        .unwrap();
    copies.remove(TASK, UncommittedChanges::Discard).unwrap();

    assert_eq!(contents_of_files_under(&main_copy), files_before);
    assert_eq!(
        fs::read(main_copy.join(".git/config")).unwrap(),
        config_before
    );
    assert_eq!(
        contents_of_files_under(&main_copy.join(".git/hooks")),
        hooks_before
    );
    assert_eq!(git(&main_copy, &["for-each-ref"]), references_before);
    assert_eq!(git(&main_copy, &["symbolic-ref", "HEAD"]), branch_before);
}

#[test]
fn branches_references_and_checkpoints_do_not_carry_the_product_name() {
    let repository = repository_with_a_remote_and_a_hook();
    let main_copy = repository.main_copy();

    work_until_the_removal(&repository);

    let references = git(&main_copy, &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(
        references.lines().collect::<Vec<_>>(),
        [
            "refs/checkpoints/7/1",
            "refs/checkpoints/7/before-restore-41",
            "refs/checkpoints/7/before-restore-45",
            "refs/checkpoints/7/before-restore-50",
            "refs/checkpoints/7/before-sync-50",
            "refs/checkpoints/7/before-sync-54",
            "refs/heads/main",
            "refs/heads/task/7-fix-login",
            "refs/remotes/origin/main",
        ]
    );
    let commits_of_checkpoints = git(
        &main_copy,
        &[
            "log",
            "--no-walk",
            "--format=%an %ae %cn %ce %s",
            "--glob=refs/checkpoints",
        ],
    );
    let exclusions = read(&main_copy.join(".git/info/exclude"));
    for written_by_the_harness in [references, commits_of_checkpoints, exclusions] {
        assert!(
            !written_by_the_harness.to_lowercase().contains(PRODUCT_NAME),
            "{written_by_the_harness}"
        );
    }
}
