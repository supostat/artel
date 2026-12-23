use std::fs;

use artel_core::data_directory::{DataDirectory, DataDirectoryError};

#[test]
fn layout_follows_the_documented_paths() {
    let temporary_directory = tempfile::tempdir().unwrap();
    let root = temporary_directory.path();

    let data_directory = DataDirectory::initialize(root).unwrap();
    let project_directory = data_directory.project_directory("demo").unwrap();

    assert_eq!(data_directory.root(), root);
    assert_eq!(data_directory.workflows_directory(), root.join("workflows"));
    assert_eq!(
        data_directory.operator_socket(),
        root.join("run/operator.sock")
    );
    assert_eq!(data_directory.daemon_lock(), root.join("run/arteld.lock"));
    assert_eq!(data_directory.tools_directory(), root.join("run/tools"));
    assert_eq!(project_directory.name(), "demo");
    assert_eq!(
        project_directory.config_file(),
        root.join("projects/demo/config.toml")
    );
    assert_eq!(
        project_directory.workflows_directory(),
        root.join("projects/demo/workflows")
    );
    assert_eq!(
        project_directory.journal_directory(),
        root.join("projects/demo/journal")
    );
    assert_eq!(
        project_directory.bodies_directory(),
        root.join("projects/demo/bodies")
    );
    assert_eq!(
        project_directory.worktrees_directory(),
        root.join("projects/demo/worktrees")
    );
}

#[test]
fn initialized_data_directory_is_a_git_repository_with_a_gitignore() {
    let temporary_directory = tempfile::tempdir().unwrap();

    DataDirectory::initialize(temporary_directory.path()).unwrap();

    assert!(temporary_directory.path().join(".git").is_dir());
    assert_eq!(
        fs::read_to_string(temporary_directory.path().join(".gitignore")).unwrap(),
        "/run/\n/projects/*/journal/\n/projects/*/bodies/\n/projects/*/worktrees/\n"
    );
}

#[test]
fn initializing_again_keeps_the_repository_and_an_edited_gitignore() {
    let temporary_directory = tempfile::tempdir().unwrap();
    let gitignore = temporary_directory.path().join(".gitignore");
    DataDirectory::initialize(temporary_directory.path()).unwrap();
    let head_before = fs::read_to_string(temporary_directory.path().join(".git/HEAD")).unwrap();
    fs::write(&gitignore, "/run/\n/scratch/\n").unwrap();

    DataDirectory::initialize(temporary_directory.path()).unwrap();

    assert_eq!(
        fs::read_to_string(&gitignore).unwrap(),
        "/run/\n/scratch/\n"
    );
    assert_eq!(
        fs::read_to_string(temporary_directory.path().join(".git/HEAD")).unwrap(),
        head_before
    );
}

#[test]
fn project_name_must_be_a_single_directory_name() {
    let temporary_directory = tempfile::tempdir().unwrap();
    let data_directory = DataDirectory::initialize(temporary_directory.path()).unwrap();

    for name in [
        "",
        ".",
        "..",
        "../outside",
        "nested/project",
        "/absolute",
        "trailing/",
    ] {
        let outcome = data_directory.project_directory(name);

        assert!(
            matches!(outcome, Err(DataDirectoryError::InvalidProjectName { .. })),
            "project name {name:?} was accepted"
        );
    }
}
