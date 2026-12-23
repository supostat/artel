use std::fs;
use std::path::Path;
use std::process::Command;

use artel_core::data_directory::{ConfigRevision, DataDirectory};
use artel_core::journal::Journal;
use artel_proto::{EventKind, Occurrence};
use tempfile::TempDir;

struct DataDirectoryOnDisk {
    _temporary_directory: TempDir,
    data_directory: DataDirectory,
}

impl DataDirectoryOnDisk {
    fn initialize() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        Self {
            data_directory: DataDirectory::initialize(temporary_directory.path()).unwrap(),
            _temporary_directory: temporary_directory,
        }
    }

    fn record_revision(&self) -> ConfigRevision {
        ConfigRevision::record(&self.data_directory).unwrap()
    }

    fn write_file(&self, path_inside_data_directory: &str, content: &str) {
        let path = self.data_directory.root().join(path_inside_data_directory);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn commit_count(&self) -> usize {
        git_output(self.data_directory.root(), &["rev-list", "--count", "HEAD"])
            .trim()
            .parse()
            .unwrap()
    }

    fn committed_files(&self) -> Vec<String> {
        git_output(
            self.data_directory.root(),
            &["ls-tree", "-r", "--name-only", "HEAD"],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }
}

fn git_output(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {arguments:?} failed");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn first_record_commits_the_initial_data_directory() {
    let on_disk = DataDirectoryOnDisk::initialize();

    let revision = on_disk.record_revision();

    assert_eq!(
        revision.commit(),
        git_output(on_disk.data_directory.root(), &["rev-parse", "HEAD"]).trim()
    );
    assert_eq!(on_disk.commit_count(), 1);
    assert_eq!(on_disk.committed_files(), [".gitignore"]);
}

#[test]
fn unchanged_data_directory_keeps_its_revision() {
    let on_disk = DataDirectoryOnDisk::initialize();
    let first_revision = on_disk.record_revision();

    let second_revision = on_disk.record_revision();

    assert_eq!(second_revision, first_revision);
    assert_eq!(on_disk.commit_count(), 1);
}

#[test]
fn edited_file_gives_a_new_commit_and_a_new_revision() {
    let on_disk = DataDirectoryOnDisk::initialize();
    on_disk.write_file("projects/demo/config.toml", "[gate]\noutput_tail = 200\n");
    let revision_before_the_edit = on_disk.record_revision();

    on_disk.write_file("projects/demo/config.toml", "[gate]\noutput_tail = 50\n");
    let revision_after_the_edit = on_disk.record_revision();

    assert_ne!(revision_after_the_edit, revision_before_the_edit);
    assert_eq!(on_disk.commit_count(), 2);
    assert_eq!(
        git_output(
            on_disk.data_directory.root(),
            &["show", "HEAD:projects/demo/config.toml"]
        ),
        "[gate]\noutput_tail = 50\n"
    );
}

#[test]
fn several_uncommitted_changes_are_recorded_as_one_commit() {
    let on_disk = DataDirectoryOnDisk::initialize();
    on_disk.write_file("workflows/feature.toml", "name = \"feature\"\n");
    on_disk.write_file("workflows/review.md", "Проверь дифф.\n");
    on_disk.record_revision();

    on_disk.write_file("workflows/feature.toml", "name = \"feature\"\nsteps = []\n");
    on_disk.write_file("workflows/plan.md", "Составь план.\n");
    fs::remove_file(on_disk.data_directory.root().join("workflows/review.md")).unwrap();
    on_disk.record_revision();

    assert_eq!(on_disk.commit_count(), 2);
    assert_eq!(
        on_disk.committed_files(),
        [".gitignore", "workflows/feature.toml", "workflows/plan.md"]
    );
}

#[test]
fn journal_and_bodies_stay_out_of_the_commit() {
    let on_disk = DataDirectoryOnDisk::initialize();
    on_disk.write_file("projects/demo/config.toml", "[gate]\noutput_tail = 200\n");
    let revision_before_the_events = on_disk.record_revision();

    let project_directory = on_disk.data_directory.project_directory("demo").unwrap();
    let opened_at = "2026-12-23T09:00:00Z".parse().unwrap();
    let mut journal = Journal::open(&project_directory, opened_at).unwrap();
    journal
        .append_with_body(
            Occurrence::new(opened_at, EventKind::AgentMessage),
            b"message text",
        )
        .unwrap();
    let revision_after_the_events = on_disk.record_revision();

    assert!(
        project_directory
            .journal_directory()
            .join("2026-12-23.jsonl")
            .is_file()
    );
    assert!(
        project_directory
            .bodies_directory()
            .join("2026-12-23/1.txt")
            .is_file()
    );
    assert_eq!(revision_after_the_events, revision_before_the_events);
    assert_eq!(
        on_disk.committed_files(),
        [".gitignore", "projects/demo/config.toml"]
    );
}

#[test]
fn runtime_files_and_task_copies_stay_out_of_the_commit() {
    let on_disk = DataDirectoryOnDisk::initialize();
    let revision_before_the_runtime_files = on_disk.record_revision();

    on_disk.write_file("run/arteld.lock", "4242\n");
    on_disk.write_file("projects/demo/worktrees/demo-1/README.md", "copy\n");
    let revision_after_the_runtime_files = on_disk.record_revision();

    assert_eq!(
        revision_after_the_runtime_files,
        revision_before_the_runtime_files
    );
    assert_eq!(on_disk.committed_files(), [".gitignore"]);
}
