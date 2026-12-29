mod demo_repository;

use std::fs;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_worktree::{
    CopyError, CopySettings, CopySettingsError, ProjectCopies, UncommittedChanges,
};
use demo_repository::{
    DemoRepository, PATHS_OUTSIDE_GIT, PROJECT, commit_everything, git, read, write,
};
use toml::Table;

const TASK: u64 = 7;
const TITLE: &str = "Fix login: 2FA & вход";
const BRANCH: &str = "task/7-fix-login-2fa-vhod";

fn exclusions_added_to(repository: &DemoRepository) -> Vec<String> {
    read(&repository.main_copy().join(".git/info/exclude"))
        .lines()
        .filter(|line| line.starts_with('/'))
        .map(str::to_owned)
        .collect()
}

fn switch_the_main_copy_to_a_newer_branch(repository: &DemoRepository) -> String {
    let main_copy = repository.main_copy();
    git(&main_copy, &["switch", "--quiet", "--create", "develop"]);
    write(&main_copy.join("src/app.txt"), "version of develop\n");
    commit_everything(&main_copy, "Change the app on develop")
}

#[test]
fn section_of_a_real_project_config_gives_the_scripts_and_a_copy_in_the_data_directory() {
    let repository = DemoRepository::new();
    let data_directory = DataDirectory::initialize(repository.root().join("data")).unwrap();
    let project_directory = data_directory.project_directory(PROJECT).unwrap();
    write(
        &project_directory.config_file(),
        "[worktree]\nbranch = \"work/{slug}/{number}\"\nsetup = [\"make deps\"]\nteardown = [\"make clean\"]\n",
    );
    let shared_settings = SharedSettings::load(
        &repository.root().join("config"),
        &repository.root().join("home"),
    )
    .unwrap();
    let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
    let project_settings =
        ProjectSettings::load(&project_directory, &shared_settings, &accepted_files).unwrap();

    let settings = CopySettings::from_section(project_settings.worktree_section()).unwrap();
    let copies = ProjectCopies::new(
        PROJECT,
        repository.main_copy(),
        project_directory.worktrees_directory(),
        settings.clone(),
    );
    let copy = copies.create(TASK, TITLE).unwrap();

    assert_eq!(settings.setup(), ["make deps"]);
    assert_eq!(settings.teardown(), ["make clean"]);
    assert_eq!(
        copy.directory(),
        project_directory.worktrees_directory().join("demo-7")
    );
    assert_eq!(copy.branch(), Some("work/fix-login-2fa-vhod/7"));
}

#[test]
fn unknown_key_of_the_section_is_refused_by_name() {
    let section: Table = "share = [\"vendor-cache\"]\nkeep_warm = 2\n"
        .parse()
        .unwrap();

    let refusal = CopySettings::from_section(&section).unwrap_err();

    assert_eq!(
        refusal,
        CopySettingsError::UnknownKey {
            key: "keep_warm".to_owned()
        }
    );
    assert_eq!(
        refusal.to_string(),
        "field `worktree.keep_warm` is not known"
    );
}

#[test]
fn value_of_a_wrong_form_is_refused_with_its_key() {
    let sections_with_the_refused_key = [
        ("root = \"copies\"", "root"),
        ("branch = \"task/{id}\"", "branch"),
        ("branch = \"\"", "branch"),
        ("branch = \"task/{slug}\"", "branch"),
        ("base = 3", "base"),
        ("setup = \"make deps\"", "setup"),
        ("teardown = [1]", "teardown"),
        ("share = [\"../outside\"]", "share"),
        ("share = [\"/etc\"]", "share"),
        ("copy = [\"\"]", "copy"),
    ];
    for (section, refused_key) in sections_with_the_refused_key {
        let refusal = CopySettings::from_section(&section.parse::<Table>().unwrap()).unwrap_err();

        assert!(
            matches!(refusal, CopySettingsError::InvalidValue { key, .. } if key == refused_key),
            "{section}: {refusal}"
        );
    }
}

#[test]
fn copy_is_created_outside_the_repository_on_a_branch_named_by_number_and_slug() {
    let repository = DemoRepository::new();

    let copy = repository.copies("").create(TASK, TITLE).unwrap();

    assert_eq!(copy.task(), TASK);
    assert_eq!(copy.directory(), repository.copies_root().join("demo-7"));
    assert!(!copy.directory().starts_with(repository.main_copy()));
    assert_eq!(copy.branch(), Some(BRANCH));
    assert_eq!(
        git(copy.directory(), &["symbolic-ref", "--short", "HEAD"]),
        BRANCH
    );
    assert_eq!(
        read(&copy.directory().join("src/app.txt")),
        "first version\n"
    );
}

fn branch_of_a_task_titled(title: &str, worktree_section: &str) -> String {
    let repository = DemoRepository::new();
    let copy = repository
        .copies(worktree_section)
        .create(TASK, title)
        .unwrap();
    copy.branch().unwrap().to_owned()
}

#[test]
fn russian_letters_of_the_title_are_written_in_latin() {
    let titles_and_branches = [
        ("Починить вход по паролю", "task/7-pochinit-vhod-po-parolyu"),
        (
            "Съешь ЕЩЁ этих мягких французских булок",
            "task/7-sesh-eshche-etih-myagkih-frantsuzskih-bulok",
        ),
        ("Жёлтый цвет; объём", "task/7-zheltyy-tsvet-obem"),
    ];
    for (title, branch) in titles_and_branches {
        assert_eq!(branch_of_a_task_titled(title, ""), branch);
    }
}

#[test]
fn title_without_letters_and_digits_leaves_no_separator_in_the_branch() {
    let schemes_and_branches = [
        ("task/{number}-{slug}", "task/7"),
        ("work/{slug}/{number}", "work/7"),
        ("{slug}-{number}", "7"),
        ("task/{number}.{slug}", "task/7"),
        ("task/{slug}{number}", "task/7"),
        ("{slug}/{slug}/{number}", "7"),
    ];
    for (scheme, branch) in schemes_and_branches {
        assert_eq!(
            branch_of_a_task_titled("?!", &format!("branch = {scheme:?}")),
            branch,
            "scheme {scheme}"
        );
    }
}

#[test]
fn scheme_without_the_number_is_refused_with_the_reason() {
    let section: Table = "branch = \"task/{slug}\"".parse().unwrap();

    let refusal = CopySettings::from_section(&section).unwrap_err();

    assert_eq!(
        refusal.to_string(),
        "field `worktree.branch` must be a branch name with {number} in it, \
         because tasks with the same title would share one branch without it"
    );
}

#[test]
fn slug_of_a_long_title_is_cut_to_sixty_characters() {
    let repository = DemoRepository::new();
    let long_title = "word ".repeat(40);

    let copy = repository.copies("").create(TASK, &long_title).unwrap();

    let slug_of_twelve_words = ["word"; 12].join("-");
    assert_eq!(
        copy.branch(),
        Some(format!("task/7-{slug_of_twelve_words}").as_str())
    );
}

#[test]
fn branch_starts_from_the_branch_of_the_main_copy_when_no_base_is_set() {
    let repository = DemoRepository::new();
    let commit_of_develop = switch_the_main_copy_to_a_newer_branch(&repository);

    let copy = repository.copies("").create(TASK, TITLE).unwrap();

    assert_eq!(
        git(copy.directory(), &["rev-parse", "HEAD"]),
        commit_of_develop
    );
}

#[test]
fn branch_starts_from_the_base_of_the_settings() {
    let repository = DemoRepository::new();
    let commit_of_main = git(&repository.main_copy(), &["rev-parse", "main"]);
    switch_the_main_copy_to_a_newer_branch(&repository);

    let copy = repository
        .copies("base = \"main\"")
        .create(TASK, TITLE)
        .unwrap();

    assert_eq!(
        git(copy.directory(), &["rev-parse", "HEAD"]),
        commit_of_main
    );
}

#[test]
fn root_of_the_settings_replaces_the_default_directory_of_copies() {
    let repository = DemoRepository::new();
    let root_of_the_settings = repository.root().join("elsewhere/copies");
    let section = format!("root = \"{}\"", root_of_the_settings.display());

    let copy = repository.copies(&section).create(TASK, TITLE).unwrap();

    assert_eq!(copy.directory(), root_of_the_settings.join("demo-7"));
    assert!(!repository.copies_root().exists());
}

#[test]
fn root_inside_the_repository_is_refused_and_nothing_is_created() {
    let repository = DemoRepository::new();
    let root_inside = repository.main_copy().join("copies");
    let section = format!("root = \"{}\"", root_inside.display());

    let refusal = repository.copies(&section).create(TASK, TITLE).unwrap_err();

    assert!(
        matches!(&refusal, CopyError::CopiesInsideRepository { root, .. } if *root == root_inside),
        "{refusal}"
    );
    assert!(!root_inside.exists());
    assert_eq!(repository.task_branches(), "");
}

#[test]
fn shared_path_is_a_link_to_the_main_copy() {
    let repository = DemoRepository::with_paths_outside_git();

    let copy = repository
        .copies(PATHS_OUTSIDE_GIT)
        .create(TASK, TITLE)
        .unwrap();

    let link = copy.directory().join("vendor-cache");
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(
        fs::read_link(&link).unwrap(),
        repository.main_copy().join("vendor-cache")
    );
    assert_eq!(read(&link.join("package/index.txt")), "cached package\n");
}

#[test]
fn copied_path_is_a_file_of_its_own() {
    let repository = DemoRepository::with_paths_outside_git();

    let copy = repository
        .copies(PATHS_OUTSIDE_GIT)
        .create(TASK, TITLE)
        .unwrap();

    let copied_file = copy.directory().join("settings/local.toml");
    assert_eq!(read(&copied_file), "token = \"local\"\n");
    write(&copied_file, "token = \"of the task\"\n");
    assert_eq!(
        read(&repository.main_copy().join("settings/local.toml")),
        "token = \"local\"\n"
    );
}

#[test]
fn copied_directory_keeps_its_files_and_links() {
    let repository = DemoRepository::with_paths_outside_git();
    let settings_of_the_main_copy = repository.main_copy().join("settings");
    write(
        &settings_of_the_main_copy.join("stack/ports.toml"),
        "web = 3000\n",
    );
    std::os::unix::fs::symlink("local.toml", settings_of_the_main_copy.join("current.toml"))
        .unwrap();

    let copy = repository
        .copies("copy = [\"settings\"]")
        .create(TASK, TITLE)
        .unwrap();

    let copied_settings = copy.directory().join("settings");
    assert_eq!(
        read(&copied_settings.join("stack/ports.toml")),
        "web = 3000\n"
    );
    assert_eq!(
        fs::read_link(copied_settings.join("current.toml")).unwrap(),
        std::path::Path::new("local.toml")
    );
    assert_eq!(
        read(&copied_settings.join("current.toml")),
        "token = \"local\"\n"
    );
}

#[test]
fn copy_with_paths_outside_git_has_no_uncommitted_changes() {
    let repository = DemoRepository::with_paths_outside_git();

    let copy = repository
        .copies(PATHS_OUTSIDE_GIT)
        .create(TASK, TITLE)
        .unwrap();

    assert_eq!(git(copy.directory(), &["status", "--porcelain"]), "");
    assert!(!copy.has_uncommitted_changes().unwrap());
}

#[test]
fn only_paths_git_does_not_ignore_are_excluded_and_only_once() {
    let repository = DemoRepository::with_paths_outside_git();
    write(&repository.main_copy().join("debug.log"), "noise\n");
    let copies = repository
        .copies("share = [\"vendor-cache\"]\ncopy = [\"settings/local.toml\", \"debug.log\"]");

    copies.create(3, "Earlier task").unwrap();
    copies.create(TASK, TITLE).unwrap();

    assert_eq!(
        exclusions_added_to(&repository),
        ["/vendor-cache", "/settings/local.toml"]
    );
}

#[test]
fn path_with_pattern_characters_is_excluded_by_its_exact_name() {
    let repository = DemoRepository::new();
    write(
        &repository.main_copy().join("cache[1]/index.txt"),
        "cached\n",
    );

    let copy = repository
        .copies("share = [\"cache[1]\"]")
        .create(TASK, TITLE)
        .unwrap();

    assert!(!copy.has_uncommitted_changes().unwrap());
    write(&copy.directory().join("cache1"), "not the shared path\n");
    assert_eq!(
        git(copy.directory(), &["status", "--porcelain"]),
        "?? cache1"
    );
}

#[test]
fn path_missing_in_the_main_copy_is_refused_before_anything_is_created() {
    let repository = DemoRepository::new();

    let refusal = repository
        .copies("share = [\"vendor-cache\"]")
        .create(TASK, TITLE)
        .unwrap_err();

    assert!(
        matches!(
            &refusal,
            CopyError::SourceMissing { key: "share", path, .. } if path == "vendor-cache"
        ),
        "{refusal}"
    );
    assert!(!repository.copies_root().exists());
    assert_eq!(repository.task_branches(), "");
}

#[test]
fn path_tracked_by_the_repository_is_refused_before_anything_is_created() {
    let repository = DemoRepository::new();

    let refusal = repository
        .copies("copy = [\"src/app.txt\"]")
        .create(TASK, TITLE)
        .unwrap_err();

    assert!(
        matches!(
            &refusal,
            CopyError::PathTrackedByRepository { key: "copy", path } if path == "src/app.txt"
        ),
        "{refusal}"
    );
    assert!(!repository.copies_root().exists());
    assert_eq!(repository.task_branches(), "");
}

#[test]
fn copies_are_listed_by_task_and_found_by_its_number() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy_of_the_later_task = copies.create(TASK, TITLE).unwrap();
    let copy_of_the_earlier_task = copies.create(3, "Earlier task").unwrap();

    assert_eq!(
        copies.list().unwrap(),
        [copy_of_the_earlier_task, copy_of_the_later_task.clone()]
    );
    assert_eq!(copies.of_task(TASK).unwrap(), Some(copy_of_the_later_task));
    assert_eq!(copies.of_task(4).unwrap(), None);
}

#[test]
fn project_without_copies_lists_nothing() {
    let repository = DemoRepository::new();

    assert_eq!(repository.copies("").list().unwrap(), []);
}

#[test]
fn worktrees_the_human_made_are_not_listed_as_copies() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy = copies.create(TASK, TITLE).unwrap();
    let worktree_beside_the_copies = repository.copies_root().join("experiment");
    let worktree_elsewhere = repository.root().join("demo-9");
    for (worktree, branch) in [
        (&worktree_beside_the_copies, "experiment"),
        (&worktree_elsewhere, "hotfix"),
    ] {
        git(
            &repository.main_copy(),
            &[
                "worktree",
                "add",
                "--quiet",
                "-b",
                branch,
                worktree.to_str().unwrap(),
            ],
        );
    }

    assert_eq!(copies.list().unwrap(), [copy]);
}

#[test]
fn removal_takes_the_directory_and_leaves_the_branch() {
    let repository = DemoRepository::with_paths_outside_git();
    let copies = repository.copies(PATHS_OUTSIDE_GIT);
    let copy = copies.create(TASK, TITLE).unwrap();
    write(&copy.directory().join("src/app.txt"), "work of the agent\n");
    let commit_of_the_agent = commit_everything(copy.directory(), "Change the app");

    copies.remove(TASK, UncommittedChanges::Keep).unwrap();

    assert!(!copy.directory().exists());
    assert_eq!(copies.list().unwrap(), []);
    assert_eq!(
        git(&repository.main_copy(), &["rev-parse", BRANCH]),
        commit_of_the_agent
    );
}

#[test]
fn copy_with_uncommitted_changes_is_removed_only_on_confirmation() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy = copies.create(TASK, TITLE).unwrap();
    write(&copy.directory().join("notes/draft.txt"), "draft\n");

    let refusal = copies.remove(TASK, UncommittedChanges::Keep).unwrap_err();

    assert!(
        matches!(refusal, CopyError::UncommittedChanges { task: TASK }),
        "{refusal}"
    );
    assert_eq!(read(&copy.directory().join("notes/draft.txt")), "draft\n");

    copies.remove(TASK, UncommittedChanges::Discard).unwrap();

    assert!(!copy.directory().exists());
    assert_eq!(repository.task_branches().trim(), BRANCH);
}

#[test]
fn copy_whose_directory_was_deleted_by_hand_is_removed_and_frees_its_branch() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy = copies.create(TASK, TITLE).unwrap();
    fs::remove_dir_all(copy.directory()).unwrap();

    let has_uncommitted_changes = copy.has_uncommitted_changes().unwrap();
    copies.remove(TASK, UncommittedChanges::Keep).unwrap();
    let next_copy = copies.create_on_existing_branch(TASK + 1, BRANCH).unwrap();

    assert!(!has_uncommitted_changes);
    assert_eq!(copies.list().unwrap(), [next_copy]);
}

#[test]
fn removal_of_a_copy_that_may_be_gone_already_is_repeatable_and_keeps_uncommitted_work() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy = copies.create(TASK, TITLE).unwrap();
    let draft = copy.directory().join("draft.txt");
    write(&draft, "draft\n");

    let refusal = copies
        .remove_if_present(TASK, UncommittedChanges::Keep)
        .unwrap_err();
    let draft_after_the_refusal = read(&draft);
    fs::remove_file(&draft).unwrap();
    for _ in 0..2 {
        copies
            .remove_if_present(TASK, UncommittedChanges::Keep)
            .unwrap();
    }

    assert!(
        matches!(refusal, CopyError::UncommittedChanges { task: TASK }),
        "{refusal}"
    );
    assert_eq!(draft_after_the_refusal, "draft\n");
    assert_eq!(copies.list().unwrap(), []);
}

#[test]
fn edit_of_a_tracked_file_counts_as_an_uncommitted_change() {
    let repository = DemoRepository::new();
    let copies = repository.copies("");
    let copy = copies.create(TASK, TITLE).unwrap();
    write(&copy.directory().join("src/app.txt"), "edited\n");

    let refusal = copies.remove(TASK, UncommittedChanges::Keep).unwrap_err();

    assert!(
        matches!(refusal, CopyError::UncommittedChanges { task: TASK }),
        "{refusal}"
    );
    assert!(copy.directory().exists());
}

#[test]
fn shared_directory_of_the_main_copy_survives_the_removal_of_a_copy() {
    let repository = DemoRepository::with_paths_outside_git();
    let copies = repository.copies(PATHS_OUTSIDE_GIT);
    copies.create(TASK, TITLE).unwrap();

    copies.remove(TASK, UncommittedChanges::Discard).unwrap();

    assert_eq!(
        read(
            &repository
                .main_copy()
                .join("vendor-cache/package/index.txt")
        ),
        "cached package\n"
    );
}

#[test]
fn removal_of_a_task_without_a_copy_is_refused() {
    let repository = DemoRepository::new();

    let refusal = repository
        .copies("")
        .remove(TASK, UncommittedChanges::Discard)
        .unwrap_err();

    assert!(
        matches!(refusal, CopyError::NoCopyOfTask { task: TASK }),
        "{refusal}"
    );
}
