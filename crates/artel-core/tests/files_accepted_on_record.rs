mod data_on_disk;

use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};

use artel_core::data_directory::{AcceptedFiles, DataDirectoryError};
use data_on_disk::{DataOnDisk, paths_changed_since, without_hanging};

const TEMPLATE: &str = "workflows/feature.toml";
const ONE_MEBIBYTE: usize = 1024 * 1024;

struct Record {
    revision: String,
    sha256: String,
}

impl Record {
    fn of(accepted_files: &AcceptedFiles) -> Self {
        Self {
            revision: accepted_files.revision().unwrap().commit().to_owned(),
            sha256: accepted_files.sha256(),
        }
    }

    fn read(&self, data: &DataOnDisk) -> Result<AcceptedFiles, DataDirectoryError> {
        let data_directory = data.data_directory.clone();
        let (revision, sha256) = (self.revision.clone(), self.sha256.clone());
        without_hanging(move || AcceptedFiles::recorded_as(&data_directory, &revision, &sha256))
    }
}

fn text_in(accepted_files: &AcceptedFiles, data: &DataOnDisk, path: &str) -> Option<String> {
    accepted_files
        .text_of(&data.path(path))
        .unwrap()
        .map(str::to_owned)
}

fn object_of(data: &DataOnDisk, path: &str) -> String {
    data.git(&["rev-parse", &format!("HEAD:{path}")])
}

fn remove_the_object(data: &DataOnDisk, object: &str) {
    let (directory, file) = object.split_at(2);
    fs::remove_file(data.path(&format!(".git/objects/{directory}/{file}"))).unwrap();
}

fn remove_every_object(data: &DataOnDisk) {
    fs::remove_dir_all(data.path(".git/objects")).unwrap();
    fs::create_dir(data.path(".git/objects")).unwrap();
}

#[test]
fn files_that_stayed_as_they_were_accepted_have_no_change() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let record = Record::of(&data.accepted_files());

    let accepted_files = record.read(&data).unwrap();

    assert!(paths_changed_since(&accepted_files).is_empty());
    assert_eq!(accepted_files.revision().unwrap().commit(), record.revision);
    assert_eq!(accepted_files.sha256(), record.sha256);
}

#[test]
fn files_changed_since_then_are_read_as_they_were_accepted() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    data.write("projects/demo/config.toml", "accepted");
    let record = Record::of(&data.accepted_files());
    data.write(TEMPLATE, "changed");
    data.write("workflows/added.toml", "added");
    fs::remove_file(data.path("projects/demo/config.toml")).unwrap();

    let accepted_files = record.read(&data).unwrap();

    assert_eq!(
        text_in(&accepted_files, &data, TEMPLATE).as_deref(),
        Some("accepted")
    );
    assert_eq!(
        paths_changed_since(&accepted_files),
        [
            "projects/demo/config.toml",
            "workflows/added.toml",
            TEMPLATE
        ]
    );
    assert_eq!(accepted_files.revision().unwrap().commit(), record.revision);
}

#[test]
fn change_committed_by_somebody_else_is_still_a_change() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let record = Record::of(&data.accepted_files());
    data.write(TEMPLATE, "changed");
    data.git(&["add", "--all"]);
    data.git(&["commit", "--quiet", "--message", "Somebody was here"]);

    let accepted_files = record.read(&data).unwrap();

    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
    assert_eq!(
        text_in(&accepted_files, &data, TEMPLATE).as_deref(),
        Some("accepted")
    );
}

#[test]
fn links_programs_and_large_files_come_back_from_git_as_they_were_accepted() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    data.write("notes/large.bin", vec![b'a'; ONE_MEBIBYTE + 1]);
    data.write("scripts/dump.sh", "true\n");
    fs::set_permissions(data.path("scripts/dump.sh"), Permissions::from_mode(0o755)).unwrap();
    symlink("nowhere", data.path("workflows/link.toml")).unwrap();
    let record = Record::of(&data.accepted_files());
    data.write(TEMPLATE, "changed");

    let accepted_files = record.read(&data).unwrap();

    assert_eq!(paths_changed_since(&accepted_files), [TEMPLATE]);
    assert_eq!(accepted_files.sha256(), record.sha256);
}

#[test]
fn accepted_files_whose_object_is_gone_are_lost_and_the_reason_names_the_revision() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let record = Record::of(&data.accepted_files());
    remove_the_object(&data, &object_of(&data, TEMPLATE));
    data.write(TEMPLATE, "changed");

    let loss = record.read(&data).unwrap_err().to_string();

    assert_eq!(
        loss,
        format!(
            "revision {} with the accepted files is lost: git does not keep the content of {TEMPLATE}",
            record.revision
        )
    );
}

#[test]
fn history_that_is_gone_begins_anew_with_the_files_that_stayed_as_they_were_accepted() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let record = Record::of(&data.accepted_files());
    remove_every_object(&data);

    let accepted_files = record.read(&data).unwrap();

    assert!(paths_changed_since(&accepted_files).is_empty());
    assert_eq!(accepted_files.sha256(), record.sha256);
    assert_eq!(
        data.git(&["log", "--format=%H"]),
        accepted_files.revision().unwrap().commit()
    );
    assert_eq!(data.git(&["status", "--porcelain"]), "");
}

#[test]
fn object_replaced_by_somebody_else_does_not_pass_for_the_accepted_one() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "accepted");
    let record = Record::of(&data.accepted_files());
    data.write("forged", "forged");
    let forged = data.git(&["hash-object", "-w", "forged"]);
    data.git(&["replace", &object_of(&data, TEMPLATE), &forged]);
    data.write(TEMPLATE, "forged");
    fs::remove_file(data.path("forged")).unwrap();

    let loss = record.read(&data).unwrap_err().to_string();

    assert_eq!(
        loss,
        format!(
            "the files that git keeps in revision {} are not the accepted ones",
            record.revision
        )
    );
}

#[test]
fn files_nobody_recorded_are_refused_to_every_reader_and_have_no_revision_until_they_are_accepted()
{
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "on the disk");
    data.accepted_files();
    let mut accepted_files = AcceptedFiles::not_recorded(&data.data_directory);
    let refusal_of_the_file = accepted_files.text_of(&data.path(TEMPLATE)).unwrap_err();
    let refusal_of_the_directory = accepted_files
        .names_in(&data.data_directory.workflows_directory())
        .unwrap_err();
    let revision_before_the_acceptance = accepted_files.revision().cloned();

    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();

    for refusal in [refusal_of_the_file, refusal_of_the_directory] {
        assert_eq!(
            refusal.to_string(),
            "arteld has no record of the settings you accepted"
        );
    }
    assert_eq!(revision_before_the_acceptance, None);
    assert_eq!(
        accepted_files.revision().unwrap().commit(),
        data.git(&["rev-parse", "HEAD"])
    );
    assert_eq!(
        accepted_files.text_of(&data.path(TEMPLATE)).unwrap(),
        Some("on the disk")
    );
}

#[test]
fn lost_files_are_refused_to_every_reader_until_the_files_on_the_disk_are_accepted() {
    let data = DataOnDisk::initialize();
    data.write(TEMPLATE, "on the disk");
    let revision = data
        .accepted_files()
        .revision()
        .unwrap()
        .commit()
        .to_owned();
    remove_every_object(&data);
    let mut accepted_files =
        AcceptedFiles::lost(&data.data_directory, &revision, "the reason".to_owned());

    let refusal = accepted_files
        .text_of(&data.path(TEMPLATE))
        .unwrap_err()
        .to_string();
    let refusal_of_the_names = accepted_files
        .names_in(&data.path("workflows"))
        .unwrap_err()
        .to_string();
    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();

    assert_eq!(
        [refusal, refusal_of_the_names],
        ["the reason", "the reason"]
    );
    assert_eq!(
        text_in(&accepted_files, &data, TEMPLATE).as_deref(),
        Some("on the disk")
    );
}

#[test]
fn only_directories_with_a_journal_are_projects_with_a_journal() {
    let data = DataOnDisk::initialize();
    fs::create_dir_all(data.path("projects/web/journal")).unwrap();
    fs::create_dir_all(data.path("projects/docs/journal")).unwrap();
    data.write("projects/never-registered/config.toml", "");
    data.write("projects/a-file", "");

    assert_eq!(
        data.data_directory.projects_with_a_journal().unwrap(),
        ["docs", "web"]
    );
}
