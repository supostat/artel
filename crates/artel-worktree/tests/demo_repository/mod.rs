#![allow(dead_code)]

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};

use artel_worktree::{CopySettings, ProjectCopies, ScriptWatch};
use tempfile::TempDir;
use toml::Table;

pub const PROJECT: &str = "demo";

pub const PATHS_OUTSIDE_GIT: &str = r#"
share = ["vendor-cache"]
copy = ["settings/local.toml"]
"#;

const IGNORED_BY_THE_PROJECT: &str = "vendor-cache/\n*.log\n";

pub struct NeverStopped;

impl ScriptWatch for NeverStopped {
    fn stop_is_requested(&self) -> bool {
        false
    }

    fn time_is_up(&self) -> bool {
        false
    }

    fn start_command(&self, mut command: Command) -> io::Result<Child> {
        command.spawn()
    }

    fn command_ended(&self) {}
}

pub fn environment_with_the_path() -> BTreeMap<String, OsString> {
    BTreeMap::from([("PATH".to_owned(), env::var_os("PATH").unwrap())])
}

pub struct DemoRepository {
    temporary_directory: TempDir,
}

impl DemoRepository {
    pub fn new() -> Self {
        let repository = Self {
            temporary_directory: tempfile::tempdir().unwrap(),
        };
        let main_copy = repository.main_copy();
        fs::create_dir_all(&main_copy).unwrap();
        git(&main_copy, &["init", "--quiet", "--initial-branch=main"]);
        write(&main_copy.join(".gitignore"), IGNORED_BY_THE_PROJECT);
        write(&main_copy.join("README.md"), "Demo\n");
        write(&main_copy.join("src/app.txt"), "first version\n");
        commit_everything(&main_copy, "Start the project");
        repository
    }

    pub fn with_paths_outside_git() -> Self {
        let repository = Self::new();
        let main_copy = repository.main_copy();
        write(
            &main_copy.join("vendor-cache/package/index.txt"),
            "cached package\n",
        );
        write(
            &main_copy.join("settings/local.toml"),
            "token = \"local\"\n",
        );
        repository
    }

    pub fn root(&self) -> PathBuf {
        self.temporary_directory.path().canonicalize().unwrap()
    }

    pub fn main_copy(&self) -> PathBuf {
        self.root().join("main")
    }

    pub fn copies_root(&self) -> PathBuf {
        self.root().join("copies")
    }

    pub fn copies(&self, worktree_section: &str) -> ProjectCopies {
        ProjectCopies::new(
            PROJECT,
            self.main_copy(),
            self.copies_root(),
            settings_of(worktree_section),
        )
    }

    pub fn task_branches(&self) -> String {
        git(&self.main_copy(), &["branch", "--list", "task/*"])
    }
}

pub fn settings_of(worktree_section: &str) -> CopySettings {
    CopySettings::from_section(&worktree_section.parse::<Table>().unwrap()).unwrap()
}

pub fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = output_of_git(directory, arguments);
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

pub fn stop_git_on_a_conflict(directory: &Path, arguments: &[&str]) {
    let output = output_of_git(directory, arguments);
    assert!(
        !output.status.success(),
        "git {arguments:?} met no conflict"
    );
}

fn output_of_git(directory: &Path, arguments: &[&str]) -> Output {
    Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Demo Author")
        .env("GIT_AUTHOR_EMAIL", "author@example.com")
        .env("GIT_COMMITTER_NAME", "Demo Author")
        .env("GIT_COMMITTER_EMAIL", "author@example.com")
        .output()
        .unwrap()
}

pub fn commit_everything(directory: &Path, message: &str) -> String {
    git(directory, &["add", "--all"]);
    git(directory, &["commit", "--quiet", "--message", message]);
    git(directory, &["rev-parse", "HEAD"])
}

pub fn start_a_repository_without_commits_in(directory: &Path) {
    fs::create_dir_all(directory).unwrap();
    git(directory, &["init", "--quiet"]);
    write(&directory.join("library.txt"), "library\n");
}

pub fn start_a_repository_in(directory: &Path) {
    start_a_repository_without_commits_in(directory);
    commit_everything(directory, "Start the library");
}

pub fn write(file: &Path, contents: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, contents).unwrap();
}

pub fn read(file: &Path) -> String {
    fs::read_to_string(file).unwrap()
}
