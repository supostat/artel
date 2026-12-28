mod demo_repository;

use std::fs;
use std::path::{Path, PathBuf};

use artel_worktree::{Checkpoint, CopyError, TaskCopy};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, commit_everything, git, read, stop_git_on_a_conflict, write,
};

const TASK: u64 = 7;
const TITLE: &str = "Fix login";
const BRANCH: &str = "task/7-fix-login";
const BEFORE_FIRST_TURN: Checkpoint = Checkpoint::BeforeTurn { turn: 1 };
const REFERENCE_BEFORE_FIRST_TURN: &str = "refs/checkpoints/7/1";

struct WorkOfTheAgent {
    copy: TaskCopy,
    commit_under_the_copy: String,
    commit_of_the_agent: String,
}

fn copy_in(repository: &DemoRepository) -> TaskCopy {
    repository
        .copies(PATHS_OUTSIDE_GIT)
        .create(TASK, TITLE)
        .unwrap()
}

fn files_of(copy: &TaskCopy, reference: &str) -> Vec<String> {
    git(
        copy.directory(),
        &["ls-tree", "-r", "--name-only", reference],
    )
    .lines()
    .map(str::to_owned)
    .collect()
}

fn commit_under(copy: &TaskCopy, revision: &str) -> String {
    git(copy.directory(), &["rev-parse", revision])
}

fn work_of_the_agent_after_the_first_checkpoint(repository: &DemoRepository) -> WorkOfTheAgent {
    let copy = copy_in(repository);
    let directory = copy.directory().to_owned();
    let commit_under_the_copy = commit_under(&copy, "HEAD");
    write(&directory.join("src/app.txt"), "plan of the human\n");
    write(&directory.join("notes/draft.txt"), "draft\n");
    write(&directory.join("debug.log"), "noise\n");
    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();

    write(&directory.join("src/app.txt"), "work of the agent\n");
    write(&directory.join("src/feature.txt"), "feature\n");
    fs::remove_dir_all(directory.join("notes")).unwrap();
    let commit_of_the_agent = commit_everything(&directory, "Add the feature");
    write(&directory.join("scratch.txt"), "left uncommitted\n");
    WorkOfTheAgent {
        copy,
        commit_under_the_copy,
        commit_of_the_agent,
    }
}

#[test]
fn checkpoint_keeps_untracked_files_and_leaves_out_ignored_ones() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);
    write(&copy.directory().join("src/app.txt"), "edited\n");
    write(&copy.directory().join("notes/draft.txt"), "draft\n");
    write(&copy.directory().join("debug.log"), "noise\n");

    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();

    assert_eq!(
        files_of(&copy, REFERENCE_BEFORE_FIRST_TURN),
        [".gitignore", "README.md", "notes/draft.txt", "src/app.txt"]
    );
    assert_eq!(
        git(
            copy.directory(),
            &["show", "refs/checkpoints/7/1:src/app.txt"]
        ),
        "edited"
    );
}

#[test]
fn checkpoint_touches_neither_the_index_nor_the_branch() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);
    let directory = copy.directory();
    write(&directory.join("src/app.txt"), "staged\n");
    git(directory, &["add", "src/app.txt"]);
    write(&directory.join("src/app.txt"), "staged and edited\n");
    write(&directory.join("notes/draft.txt"), "draft\n");
    let index_file = PathBuf::from(git(
        directory,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    ));
    let index_before = fs::read(&index_file).unwrap();
    let commit_before = commit_under(&copy, "HEAD");
    let branch_before = git(directory, &["symbolic-ref", "HEAD"]);

    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();

    assert_eq!(fs::read(&index_file).unwrap(), index_before);
    assert_eq!(commit_under(&copy, "HEAD"), commit_before);
    assert_eq!(git(directory, &["symbolic-ref", "HEAD"]), branch_before);
    assert_eq!(commit_under(&copy, "refs/checkpoints/7/1^"), commit_before);
    assert_eq!(
        git(directory, &["status", "--porcelain"]),
        "MM src/app.txt\n?? notes/"
    );
}

#[test]
fn checkpoint_is_authored_by_a_neutral_name() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);

    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();

    assert_eq!(
        git(
            copy.directory(),
            &[
                "log",
                "-1",
                "--format=%an <%ae> / %cn <%ce> / %s",
                REFERENCE_BEFORE_FIRST_TURN
            ],
        ),
        "checkpoint <checkpoint@localhost> / checkpoint <checkpoint@localhost> / Checkpoint before turn 1"
    );
}

#[test]
fn each_turn_has_a_checkpoint_of_its_own() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);
    write(&copy.directory().join("src/app.txt"), "before turn 1\n");
    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();
    write(&copy.directory().join("src/app.txt"), "before turn 2\n");

    copy.save_checkpoint(Checkpoint::BeforeTurn { turn: 2 })
        .unwrap();

    assert_eq!(
        git(
            copy.directory(),
            &["for-each-ref", "--format=%(refname)", "refs/checkpoints"],
        ),
        "refs/checkpoints/7/1\nrefs/checkpoints/7/2"
    );
    assert_eq!(
        git(
            copy.directory(),
            &["show", "refs/checkpoints/7/1:src/app.txt"]
        ),
        "before turn 1"
    );
    assert_eq!(
        git(
            copy.directory(),
            &["show", "refs/checkpoints/7/2:src/app.txt"]
        ),
        "before turn 2"
    );
}

#[test]
fn restore_returns_the_files_and_the_branch_to_the_checkpoint() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(commit_under(&work.copy, "HEAD"), work.commit_under_the_copy);
    assert_eq!(git(directory, &["symbolic-ref", "--short", "HEAD"]), BRANCH);
    assert_eq!(read(&directory.join("src/app.txt")), "plan of the human\n");
    assert_eq!(read(&directory.join("notes/draft.txt")), "draft\n");
    assert!(!directory.join("src/feature.txt").exists());
    assert!(!directory.join("scratch.txt").exists());
    assert_eq!(
        git(directory, &["status", "--porcelain"]),
        " M src/app.txt\n?? notes/"
    );
}

#[test]
fn repository_without_commits_is_kept_as_a_link_next_to_the_other_files() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);
    let directory = copy.directory();
    write(&directory.join("notes/draft.txt"), "draft\n");
    let in_place_of_a_file = "README.md";
    let under_the_name_of_a_file = "src/app.txt/library";
    let next_to_the_files = "tools/new, library";
    let repositories = [
        in_place_of_a_file,
        under_the_name_of_a_file,
        next_to_the_files,
    ];
    for file in ["README.md", "src/app.txt"] {
        fs::remove_file(directory.join(file)).unwrap();
    }
    for path in repositories {
        write(&directory.join(path).join("main.txt"), "library\n");
        git(&directory.join(path), &["init", "--quiet"]);
    }

    copy.save_checkpoint(BEFORE_FIRST_TURN).unwrap();

    assert_eq!(
        files_of(&copy, REFERENCE_BEFORE_FIRST_TURN),
        [
            ".gitignore",
            in_place_of_a_file,
            "notes/draft.txt",
            under_the_name_of_a_file,
            next_to_the_files,
        ]
    );
    for path in repositories {
        let link = git(
            directory,
            &["ls-tree", REFERENCE_BEFORE_FIRST_TURN, "--", path],
        );
        assert!(link.starts_with("160000 commit "), "{link}");
    }
}

#[test]
fn restore_goes_past_a_repository_without_commits_and_leaves_it_in_place() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    let library = directory.join("tools/library");
    write(&library.join("main.txt"), "library\n");
    git(&library, &["init", "--quiet"]);

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(read(&directory.join("src/app.txt")), "plan of the human\n");
    assert!(!directory.join("scratch.txt").exists());
    assert_eq!(read(&library.join("main.txt")), "library\n");
    assert!(
        files_of(&work.copy, "refs/checkpoints/7/before-restore-41")
            .contains(&"tools/library".to_owned())
    );
}

#[test]
fn restore_leaves_ignored_files_and_paths_outside_git_in_place() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(read(&directory.join("debug.log")), "noise\n");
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
fn restore_first_saves_the_current_state_and_the_commit_of_the_agent_comes_back_from_it() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(
        commit_under(&work.copy, "refs/checkpoints/7/before-restore-41^"),
        work.commit_of_the_agent
    );
    assert_eq!(
        files_of(&work.copy, "refs/checkpoints/7/before-restore-41"),
        [
            ".gitignore",
            "README.md",
            "scratch.txt",
            "src/app.txt",
            "src/feature.txt"
        ]
    );

    work.copy
        .restore(Checkpoint::BeforeRestore { event: 41 }, 45, BRANCH)
        .unwrap();

    assert_eq!(commit_under(&work.copy, "HEAD"), work.commit_of_the_agent);
    assert_eq!(read(&directory.join("src/app.txt")), "work of the agent\n");
    assert_eq!(read(&directory.join("src/feature.txt")), "feature\n");
    assert_eq!(read(&directory.join("scratch.txt")), "left uncommitted\n");
    assert!(!directory.join("notes").exists());
    assert_eq!(git(directory, &["status", "--porcelain"]), "?? scratch.txt");
    assert_eq!(
        commit_under(&work.copy, "refs/checkpoints/7/before-restore-45^"),
        work.commit_under_the_copy
    );
}

#[test]
fn repeated_restore_keeps_the_files_saved_before_it_and_returns_the_same_ones() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    let saved_before_the_restore = work
        .copy
        .save_checkpoint_before_restore_once(41, BRANCH)
        .unwrap();
    work.copy
        .return_files_to(BEFORE_FIRST_TURN, BRANCH)
        .unwrap();

    let saved_before_the_repeated_one = work
        .copy
        .save_checkpoint_before_restore_once(41, BRANCH)
        .unwrap();
    work.copy
        .return_files_to(BEFORE_FIRST_TURN, BRANCH)
        .unwrap();

    assert_eq!(saved_before_the_repeated_one, saved_before_the_restore);
    assert_eq!(commit_under(&work.copy, "HEAD"), work.commit_under_the_copy);
    work.copy
        .restore(Checkpoint::BeforeRestore { event: 41 }, 45, BRANCH)
        .unwrap();
    assert_eq!(commit_under(&work.copy, "HEAD"), work.commit_of_the_agent);
    assert_eq!(read(&directory.join("scratch.txt")), "left uncommitted\n");
}

#[test]
fn refusals_of_a_restore_are_known_before_anything_is_touched() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    let possible = work.copy.refuse_a_restore(BEFORE_FIRST_TURN, BRANCH);
    let without_the_point = work
        .copy
        .refuse_a_restore(Checkpoint::BeforeTurn { turn: 9 }, BRANCH);
    git(directory, &["switch", "--quiet", "--create", "side"]);
    git(&repository.main_copy(), &["switch", "--quiet", BRANCH]);
    let with_the_branch_elsewhere = work.copy.refuse_a_restore(BEFORE_FIRST_TURN, BRANCH);

    assert!(possible.is_ok(), "{possible:?}");
    assert!(
        matches!(without_the_point, Err(CopyError::CheckpointNotFound { .. })),
        "{without_the_point:?}"
    );
    assert!(
        matches!(
            with_the_branch_elsewhere,
            Err(CopyError::BranchOpenElsewhere { .. })
        ),
        "{with_the_branch_elsewhere:?}"
    );
    assert_eq!(read(&directory.join("scratch.txt")), "left uncommitted\n");
    assert_eq!(
        git(
            directory,
            &["for-each-ref", "--format=%(refname)", "refs/checkpoints"],
        ),
        REFERENCE_BEFORE_FIRST_TURN
    );
}

#[test]
fn restore_to_a_checkpoint_that_was_not_saved_is_refused_and_changes_nothing() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();

    let refusal = work
        .copy
        .restore(Checkpoint::BeforeTurn { turn: 9 }, 41, BRANCH)
        .unwrap_err();

    assert!(
        matches!(
            &refusal,
            CopyError::CheckpointNotFound { reference } if reference == "refs/checkpoints/7/9"
        ),
        "{refusal}"
    );
    assert_eq!(commit_under(&work.copy, "HEAD"), work.commit_of_the_agent);
    assert_eq!(read(&directory.join("scratch.txt")), "left uncommitted\n");
    assert_eq!(
        git(
            directory,
            &["for-each-ref", "--format=%(refname)", "refs/checkpoints"],
        ),
        REFERENCE_BEFORE_FIRST_TURN
    );
}

fn current_branch(directory: &Path) -> String {
    git(directory, &["symbolic-ref", "--short", "HEAD"])
}

#[test]
fn restore_moves_the_branch_of_the_task_and_leaves_the_branch_the_agent_went_to() {
    let repository = DemoRepository::with_paths_outside_git();
    let main_copy = repository.main_copy();
    git(&main_copy, &["switch", "--quiet", "--create", "develop"]);
    write(&main_copy.join("develop.txt"), "work of the human\n");
    git(&main_copy, &["add", "develop.txt"]);
    git(
        &main_copy,
        &["commit", "--quiet", "--message", "Work on develop"],
    );
    git(&main_copy, &["switch", "--quiet", "main"]);
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    fs::remove_file(directory.join("scratch.txt")).unwrap();
    git(directory, &["switch", "--quiet", "develop"]);
    write(&directory.join("stray.txt"), "stray\n");
    let last_commit_of_develop = commit_everything(directory, "Stray work of the agent");

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(current_branch(directory), BRANCH);
    assert_eq!(commit_under(&work.copy, BRANCH), work.commit_under_the_copy);
    assert_eq!(commit_under(&work.copy, "develop"), last_commit_of_develop);
    assert_eq!(read(&directory.join("src/app.txt")), "plan of the human\n");
    assert!(!directory.join("stray.txt").exists());
    assert_eq!(
        git(directory, &["status", "--porcelain"]),
        " M src/app.txt\n?? notes/"
    );
    assert_eq!(
        commit_under(&work.copy, "refs/checkpoints/7/before-restore-41^1"),
        last_commit_of_develop
    );
    assert_eq!(
        commit_under(&work.copy, "refs/checkpoints/7/before-restore-41^2"),
        work.commit_of_the_agent
    );

    work.copy
        .restore(Checkpoint::BeforeRestore { event: 41 }, 45, BRANCH)
        .unwrap();

    assert_eq!(current_branch(directory), BRANCH);
    assert_eq!(commit_under(&work.copy, "develop"), last_commit_of_develop);
    assert_eq!(read(&directory.join("stray.txt")), "stray\n");
}

#[test]
fn restore_returns_a_copy_without_a_current_branch_to_the_branch_of_the_task() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    git(directory, &["switch", "--quiet", "--detach"]);

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(current_branch(directory), BRANCH);
    assert_eq!(commit_under(&work.copy, BRANCH), work.commit_under_the_copy);
}

#[test]
fn restore_creates_the_branch_of_the_task_again_when_the_agent_deleted_it() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    git(directory, &["switch", "--quiet", "--create", "side"]);
    git(directory, &["branch", "--quiet", "-D", BRANCH]);

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(current_branch(directory), BRANCH);
    assert_eq!(commit_under(&work.copy, BRANCH), work.commit_under_the_copy);
    assert_eq!(commit_under(&work.copy, "side"), work.commit_of_the_agent);
}

fn restore_in_the_middle_of_an_operation(start_the_operation: impl Fn(&Path)) {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    git(
        directory,
        &["switch", "--quiet", "--create", "other", "main"],
    );
    for contents in ["first of others\n", "second of others\n"] {
        write(&directory.join("src/app.txt"), contents);
        git(directory, &["commit", "--quiet", "--all", "--message=Edit"]);
    }
    let patch = git(directory, &["format-patch", "-1", "--stdout", "other"]);
    git(directory, &["switch", "--quiet", BRANCH]);
    write(&directory.join("other.patch"), &format!("{patch}\n"));
    let unfinished_operation = || {
        work.copy
            .branch_state(BRANCH, "main", "main")
            .unwrap()
            .unfinished_operation
    };
    start_the_operation(directory);
    assert!(unfinished_operation().is_some());
    for name_of_the_committer in ["user.name", "user.email"] {
        git(directory, &["config", name_of_the_committer, ""]);
    }

    work.copy.restore(BEFORE_FIRST_TURN, 41, BRANCH).unwrap();

    assert_eq!(unfinished_operation(), None);
    assert_eq!(current_branch(directory), BRANCH);
    assert_eq!(commit_under(&work.copy, BRANCH), work.commit_under_the_copy);
    assert_eq!(read(&directory.join("src/app.txt")), "plan of the human\n");
}

#[test]
fn restore_forgets_the_operation_the_agent_left_on_a_conflict() {
    for operation in [
        &["rebase", "other"][..],
        &["rebase", "--apply", "other"],
        &["am", "other.patch"],
        &["merge", "other"],
        &["cherry-pick", "other~1", "other"],
        &["revert", "other", "other~1"],
    ] {
        restore_in_the_middle_of_an_operation(|directory| {
            stop_git_on_a_conflict(directory, operation);
        });
    }
}

#[test]
fn restore_forgets_the_bisect_the_agent_did_not_finish() {
    restore_in_the_middle_of_an_operation(|directory| {
        git(directory, &["bisect", "start"]);
    });
}

#[test]
fn restore_is_refused_while_the_branch_of_the_task_is_open_in_the_main_copy() {
    let repository = DemoRepository::with_paths_outside_git();
    let work = work_of_the_agent_after_the_first_checkpoint(&repository);
    let directory = work.copy.directory();
    git(directory, &["switch", "--quiet", "--create", "side"]);
    git(&repository.main_copy(), &["switch", "--quiet", BRANCH]);

    let refusal = work
        .copy
        .restore(BEFORE_FIRST_TURN, 41, BRANCH)
        .unwrap_err();

    assert_eq!(
        refusal.to_string(),
        format!(
            "branch {BRANCH} is open in {}: switch that directory to another branch first",
            repository.main_copy().display()
        )
    );
    assert_eq!(current_branch(directory), "side");
    assert_eq!(commit_under(&work.copy, BRANCH), work.commit_of_the_agent);
    assert_eq!(read(&directory.join("scratch.txt")), "left uncommitted\n");
}

#[test]
fn copy_that_lost_its_repository_is_refused_and_the_repository_around_it_is_left_alone() {
    let repository = DemoRepository::with_paths_outside_git();
    let copy = copy_in(&repository);
    let around_the_copies = repository.root();
    git(
        &around_the_copies,
        &["init", "--quiet", "--initial-branch=main"],
    );
    write(&around_the_copies.join(".gitignore"), "/copies/\n/main/\n");
    write(&around_the_copies.join("journal.txt"), "first event\n");
    commit_everything(&around_the_copies, "Keep the journal");
    write(
        &around_the_copies.join("journal.txt"),
        "first event\nsecond event\n",
    );
    fs::remove_file(copy.directory().join(".git")).unwrap();

    let checkpoint = copy.save_checkpoint(BEFORE_FIRST_TURN);
    let restoration = copy.restore(BEFORE_FIRST_TURN, 9, BRANCH);
    let changes = copy.uncommitted_files();

    let references = git(&around_the_copies, &["for-each-ref", "--format=%(refname)"]);
    assert_eq!(references, "refs/heads/main");
    assert_eq!(
        read(&around_the_copies.join("journal.txt")),
        "first event\nsecond event\n"
    );
    for failure in [
        checkpoint.unwrap_err(),
        restoration.unwrap_err(),
        changes.unwrap_err(),
    ] {
        assert!(
            matches!(&failure, CopyError::GitFailed { output, .. }
                if output.contains("not a git repository")),
            "{failure}"
        );
    }
}
