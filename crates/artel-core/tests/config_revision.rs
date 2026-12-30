mod data_on_disk;

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};

use artel_core::daemon_record::DaemonRecord;
use artel_core::data_directory::{ConfigRevision, DataDirectoryError};
use artel_core::journal::Journal;
use artel_proto::{EventKind, Occurrence};
use data_on_disk::DataOnDisk;

fn revision_of(data: &DataOnDisk) -> ConfigRevision {
    data.accepted_files().revision().unwrap().clone()
}

fn commit_count(data: &DataOnDisk) -> String {
    data.git(&["rev-list", "--count", "HEAD"])
}

fn committed_files(data: &DataOnDisk) -> Vec<String> {
    data.git(&["ls-tree", "-r", "--name-only", "HEAD"])
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn first_record_commits_the_initial_data_directory() {
    let data = DataOnDisk::initialize();

    let revision = revision_of(&data);

    assert_eq!(revision.commit(), data.git(&["rev-parse", "HEAD"]));
    assert_eq!(commit_count(&data), "1");
    assert_eq!(committed_files(&data), [".gitignore"]);
}

#[test]
fn unchanged_data_directory_keeps_its_revision() {
    let data = DataOnDisk::initialize();
    let first_revision = revision_of(&data);

    let second_revision = revision_of(&data);

    assert_eq!(second_revision, first_revision);
    assert_eq!(commit_count(&data), "1");
}

#[test]
fn edited_file_gives_a_new_commit_and_a_new_revision() {
    let data = DataOnDisk::initialize();
    data.write("projects/demo/config.toml", "[gate]\noutput_tail = 200\n");
    let revision_before_the_edit = revision_of(&data);

    data.write("projects/demo/config.toml", "[gate]\noutput_tail = 50\n");
    let revision_after_the_edit = revision_of(&data);

    assert_ne!(revision_after_the_edit, revision_before_the_edit);
    assert_eq!(commit_count(&data), "2");
    assert_eq!(
        data.git(&["show", "HEAD:projects/demo/config.toml"]),
        "[gate]\noutput_tail = 50"
    );
}

#[test]
fn several_uncommitted_changes_are_recorded_as_one_commit() {
    let data = DataOnDisk::initialize();
    data.write("workflows/feature.toml", "name = \"feature\"\n");
    data.write("workflows/review.md", "Проверь дифф.\n");
    revision_of(&data);

    data.write("workflows/feature.toml", "name = \"feature\"\nsteps = []\n");
    data.write("workflows/plan.md", "Составь план.\n");
    fs::remove_file(data.path("workflows/review.md")).unwrap();
    revision_of(&data);

    assert_eq!(commit_count(&data), "2");
    assert_eq!(
        committed_files(&data),
        [".gitignore", "workflows/feature.toml", "workflows/plan.md"]
    );
}

#[test]
fn journal_and_bodies_stay_out_of_the_commit() {
    let data = DataOnDisk::initialize();
    data.write("projects/demo/config.toml", "[gate]\noutput_tail = 200\n");
    let revision_before_the_events = revision_of(&data);

    let project_directory = data.data_directory.project_directory("demo").unwrap();
    let opened_at = "2026-12-23T09:00:00Z".parse().unwrap();
    let home = tempfile::tempdir().unwrap();
    let daemon_record = DaemonRecord::read(&home.path().join("config"), home.path()).unwrap();
    let mut journal = Journal::begin(&project_directory, &daemon_record, opened_at).unwrap();
    journal
        .append_with_body(
            Occurrence::new(opened_at, EventKind::AgentMessage),
            b"message text",
        )
        .unwrap();
    let revision_after_the_events = revision_of(&data);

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
        committed_files(&data),
        [".gitignore", "projects/demo/config.toml"]
    );
}

#[test]
fn runtime_files_and_task_copies_stay_out_of_the_commit() {
    let data = DataOnDisk::initialize();
    let revision_before_the_runtime_files = revision_of(&data);

    data.write("run/arteld.lock", "4242\n");
    data.write("projects/demo/worktrees/demo-1/README.md", "copy\n");
    let revision_after_the_runtime_files = revision_of(&data);

    assert_eq!(
        revision_after_the_runtime_files,
        revision_before_the_runtime_files
    );
    assert_eq!(committed_files(&data), [".gitignore"]);
}

#[test]
fn commit_holds_what_was_looked_at_and_not_what_the_disk_holds_later() {
    let data = DataOnDisk::initialize();
    let mut accepted_files = data.accepted_files();
    data.write("workflows/feature.toml", "looked at");
    let found_files = accepted_files.found_on_the_disk().unwrap();

    data.write("workflows/feature.toml", "written later");
    data.write("workflows/later.toml", "written later");
    accepted_files.accept(found_files).unwrap();

    assert_eq!(
        data.git(&["show", "HEAD:workflows/feature.toml"]),
        "looked at"
    );
    assert_eq!(
        committed_files(&data),
        [".gitignore", "workflows/feature.toml"]
    );
    assert_eq!(
        data.git(&["status", "--porcelain"]),
        " M workflows/feature.toml\n?? workflows/later.toml"
    );
}

#[test]
fn next_commit_lies_over_a_foreign_one_and_matches_the_accepted_files() {
    let data = DataOnDisk::initialize();
    data.write("workflows/feature.toml", "accepted");
    let mut accepted_files = data.accepted_files();
    let revision_before = accepted_files.revision().cloned();
    data.write("workflows/feature.toml", "foreign");
    data.write("workflows/foreign.toml", "foreign");
    data.git(&["add", "--all"]);
    data.git(&["commit", "--quiet", "--message", "Foreign commit"]);
    let foreign_commit = data.git(&["rev-parse", "HEAD"]);
    data.write("workflows/feature.toml", "accepted");
    fs::remove_file(data.path("workflows/foreign.toml")).unwrap();

    let found_files = accepted_files.found_on_the_disk().unwrap();
    let changes_after_the_foreign_commit = accepted_files.paths_changed_in(&found_files).len();
    data.write("workflows/plan.toml", "added");
    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();

    assert_eq!(changes_after_the_foreign_commit, 0);
    assert_ne!(accepted_files.revision(), revision_before.as_ref());
    assert_eq!(
        accepted_files.revision().unwrap().commit(),
        data.git(&["rev-parse", "HEAD"])
    );
    assert_eq!(data.git(&["rev-parse", "HEAD^"]), foreign_commit);
    assert_eq!(
        committed_files(&data),
        [
            ".gitignore",
            "workflows/feature.toml",
            "workflows/plan.toml"
        ]
    );
    assert_eq!(
        data.git(&["show", "HEAD:workflows/feature.toml"]),
        "accepted"
    );
    assert_eq!(data.git(&["status", "--porcelain"]), "");
}

#[test]
fn change_committed_by_the_human_is_the_revision_itself() {
    let data = DataOnDisk::initialize();
    let mut accepted_files = data.accepted_files();
    data.write("workflows/feature.toml", "committed by hand");
    data.git(&["add", "--all"]);
    data.git(&["commit", "--quiet", "--message", "Describe the feature"]);

    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();

    assert_eq!(commit_count(&data), "2");
    assert_eq!(
        accepted_files.revision().unwrap().commit(),
        data.git(&["rev-parse", "HEAD"])
    );
}

#[test]
fn programs_links_and_large_files_are_committed_and_what_was_not_opened_is_not() {
    let data = DataOnDisk::initialize();
    let large_content = vec![b'#'; 2 * 1024 * 1024];
    data.write("scripts/dump.sh", "true\n");
    fs::set_permissions(data.path("scripts/dump.sh"), Permissions::from_mode(0o755)).unwrap();
    data.write("large.txt", &large_content);
    data.write("workflows/feature.toml", "text");
    symlink("workflows", data.path("templates")).unwrap();
    symlink("workflows/feature.toml", data.path("feature.toml")).unwrap();
    data.put_a_fifo_at("fifo");

    let revision = revision_of(&data);
    let revision_after_a_restart = revision_of(&data);

    let modes_and_names: Vec<String> = data
        .git(&["ls-tree", "-r", "HEAD"])
        .lines()
        .map(|line| {
            let (description, name) = line.split_once('\t').unwrap();
            format!("{} {name}", description.split(' ').next().unwrap())
        })
        .collect();
    assert_eq!(
        modes_and_names,
        [
            "100644 .gitignore",
            "100644 feature.toml",
            "100644 large.txt",
            "100755 scripts/dump.sh",
            "120000 templates",
            "100644 workflows/feature.toml",
        ]
    );
    assert_eq!(
        data.git(&["cat-file", "-s", "HEAD:large.txt"]),
        large_content.len().to_string()
    );
    assert_eq!(data.git(&["show", "HEAD:feature.toml"]), "text");
    assert_eq!(data.git(&["show", "HEAD:templates"]), "workflows");
    assert_eq!(revision_after_a_restart, revision);
}

#[test]
fn large_file_that_changed_after_the_look_is_not_committed() {
    let data = DataOnDisk::initialize();
    let mut accepted_files = data.accepted_files();
    let revision_before = accepted_files.revision().cloned();
    data.write("large.txt", vec![b'#'; 2 * 1024 * 1024]);
    let found_files = accepted_files.found_on_the_disk().unwrap();

    data.write("large.txt", vec![b'!'; 2 * 1024 * 1024]);
    let refusal = accepted_files.accept(found_files).unwrap_err();

    assert!(
        matches!(&refusal, DataDirectoryError::ChangedWhileRecorded { path }
            if *path == data.path("large.txt")),
        "{refusal}"
    );
    assert_eq!(accepted_files.revision(), revision_before.as_ref());
    assert_eq!(commit_count(&data), "1");
}

#[test]
fn repository_nested_in_the_data_directory_is_committed_file_by_file() {
    let data = DataOnDisk::initialize();
    data.write("workflows/feature.toml", "text");
    let nested = data.path("workflows");
    let nested = nested.to_str().unwrap();
    data.git(&["init", "--quiet", nested]);
    data.git(&["-C", nested, "add", "--all"]);
    data.git(&["-C", nested, "commit", "--quiet", "--message", "Templates"]);
    data.git(&["add", "--all"]);
    data.git(&[
        "commit",
        "--quiet",
        "--message",
        "Record configuration changes",
    ]);

    data.write("workflows/plan.toml", "text");
    revision_of(&data);

    assert_eq!(
        committed_files(&data),
        [
            ".gitignore",
            "workflows/feature.toml",
            "workflows/plan.toml"
        ]
    );
}
