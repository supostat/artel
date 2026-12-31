use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::{self, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use artel_core::daemon_record::{AcceptedSettings, DaemonRecord, KeeperNote, LostKeeperNotes};
use artel_core::unaccepted_files::AffectedProjects;
use artel_proto::TaskAddress;
use serde_json::{Value, json};
use tempfile::TempDir;

const SHA256_OF_ETC_ARTEL: &str =
    "c5d5195b4505ded7a812edd01ff1da6018276522f32e09d14e791f4a94103da0";

const REVISION: &str = "1f0c2b6a9d3e4f5061728394a5b6c7d8e9f00112";

struct Home {
    temporary_directory: TempDir,
}

impl Home {
    fn create() -> Self {
        Self {
            temporary_directory: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self) -> &Path {
        self.temporary_directory.path()
    }

    fn record_for(&self, config_directory: impl AsRef<Path>) -> DaemonRecord {
        DaemonRecord::read(config_directory.as_ref(), self.path()).unwrap()
    }

    fn record_with_the_data_directory(&self, data_directory: &str) -> DaemonRecord {
        let mut record = self.record_for("/etc/artel");
        record
            .keep_the_data_directory(Path::new(data_directory))
            .unwrap();
        record
    }

    fn record_with_the_accepted_settings(&self, accepted: &AcceptedSettings) -> DaemonRecord {
        let record = self.record_with_the_data_directory("/work/data");
        record.keep_the_accepted_settings(accepted).unwrap();
        record
    }
}

fn accepted_settings() -> AcceptedSettings {
    AcceptedSettings {
        accepted_at: "2026-12-30T07:26:10.226104Z".parse().unwrap(),
        revision: REVISION.to_owned(),
        files_sha256: "a1".repeat(32),
        shared_config_sha256: Some("b2".repeat(32)),
    }
}

fn keeper_note() -> KeeperNote {
    KeeperNote {
        pid: 4242,
        started_at: "2026-12-31T07:26:10Z".parse().unwrap(),
        task: TaskAddress {
            project: "web".to_owned(),
            task: 1,
        },
        agent: "scripted".to_owned(),
    }
}

fn names<const COUNT: usize>(names: [&str; COUNT]) -> BTreeSet<OsString> {
    names.map(OsString::from).into()
}

fn file_with_the_keeper_note(record: &DaemonRecord) -> PathBuf {
    record.directory().join("keepers/4242-1798701970")
}

fn file_with_the_accepted_settings(record: &DaemonRecord) -> PathBuf {
    record.directory().join("accepted-settings")
}

fn file_with_the_data_directory(record: &DaemonRecord) -> PathBuf {
    record.directory().join("data-directory")
}

fn file_with_the_niceness_threshold(record: &DaemonRecord) -> PathBuf {
    record.directory().join("niceness-threshold")
}

fn permissions_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn record_lies_in_the_home_under_the_sha256_of_the_path_of_the_config_directory() {
    let home = Home::create();

    let record = home.record_for("/etc/artel");

    assert_eq!(
        record.directory(),
        home.path()
            .join(".local/state/artel")
            .join(SHA256_OF_ETC_ARTEL)
    );
    assert_eq!(
        record.end_of_the_journal("demo"),
        record.directory().join("journals/demo")
    );
    assert_eq!(record.data_directory(), None);
    assert!(!home.path().join(".local").exists());
}

#[test]
fn every_spelling_of_one_path_leads_to_one_record() {
    let home = Home::create();
    let place = home.record_for("/etc/artel").directory().to_owned();

    for spelling in ["/etc/artel/", "/etc//artel", "/etc/./artel", "/etc/artel/."] {
        assert_eq!(home.record_for(spelling).directory(), place, "{spelling}");
    }
}

#[test]
fn another_config_directory_has_another_record() {
    let home = Home::create();
    let config_directory = home.path().join("config");
    let link = home.path().join("link");
    fs::create_dir(&config_directory).unwrap();
    symlink(&config_directory, &link).unwrap();
    let place = home.record_for(&config_directory).directory().to_owned();

    for other in [
        link,
        home.path().join("other"),
        config_directory.join("../config"),
    ] {
        assert_ne!(home.record_for(&other).directory(), place, "{other:?}");
    }
}

#[test]
fn relative_path_of_the_config_directory_is_taken_from_the_current_one() {
    let home = Home::create();
    let current_directory = std::env::current_dir().unwrap();

    assert_eq!(
        home.record_for("config").directory(),
        home.record_for(current_directory.join("config"))
            .directory()
    );
}

#[test]
fn accepted_data_directory_is_read_back() {
    let home = Home::create();

    let written = home.record_with_the_data_directory("/work/artel data");

    assert_eq!(
        written.data_directory(),
        Some(Path::new("/work/artel data"))
    );
    assert_eq!(
        fs::read(file_with_the_data_directory(&written)).unwrap(),
        "/work/artel data\n".as_bytes()
    );
    assert_eq!(
        home.record_for("/etc/artel").data_directory(),
        Some(Path::new("/work/artel data"))
    );
}

#[test]
fn record_is_open_to_the_owner_only() {
    let home = Home::create();
    let record = home.record_with_the_data_directory("/work/data");
    fs::set_permissions(record.directory(), Permissions::from_mode(0o755)).unwrap();

    home.record_with_the_data_directory("/work/data");

    assert_eq!(permissions_of(record.directory()), 0o700);
    assert_eq!(
        permissions_of(&file_with_the_data_directory(&record)),
        0o600
    );
}

#[test]
fn spoiled_file_with_the_data_directory_is_the_same_as_none() {
    let home = Home::create();
    let file = file_with_the_data_directory(&home.record_with_the_data_directory("/work/data"));

    for spoiled in ["", "\n", "/work/data", "work/data\n"] {
        fs::write(&file, spoiled).unwrap();
        assert_eq!(
            home.record_for("/etc/artel").data_directory(),
            None,
            "{spoiled:?}"
        );
    }
}

#[test]
fn link_or_directory_in_place_of_the_file_is_not_read_and_gives_way_to_the_next_record() {
    let home = Home::create();
    let file = file_with_the_data_directory(&home.record_with_the_data_directory("/work/data"));
    let foreign_file = home.path().join("foreign");
    fs::write(&foreign_file, "/work/foreign\n").unwrap();

    fs::remove_file(&file).unwrap();
    symlink(&foreign_file, &file).unwrap();
    assert_eq!(home.record_for("/etc/artel").data_directory(), None);
    home.record_with_the_data_directory("/work/data");
    assert_eq!(fs::read(&foreign_file).unwrap(), b"/work/foreign\n");

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    fs::write(file.join("inside"), "kept").unwrap();
    assert_eq!(home.record_for("/etc/artel").data_directory(), None);
    home.record_with_the_data_directory("/work/data");

    assert_eq!(
        fs::read(&file).unwrap(),
        [Path::new("/work/data").as_os_str().as_bytes(), b"\n"].concat()
    );
    assert_eq!(
        fs::read(file.with_added_extension("foreign").join("inside")).unwrap(),
        b"kept"
    );
}

#[test]
fn accepted_settings_are_read_back_from_four_lines() {
    let home = Home::create();
    let with_a_shared_config = accepted_settings();
    let without_a_shared_config = AcceptedSettings {
        shared_config_sha256: None,
        ..accepted_settings()
    };

    assert_eq!(home.record_for("/etc/artel").accepted_settings(), None);
    for (accepted, last_line) in [
        (with_a_shared_config, "b2".repeat(32)),
        (without_a_shared_config, "none".to_owned()),
    ] {
        let record = home.record_with_the_accepted_settings(&accepted);

        assert_eq!(
            fs::read_to_string(file_with_the_accepted_settings(&record)).unwrap(),
            format!(
                "2026-12-30T07:26:10.226104Z\n{REVISION}\n{}\n{last_line}\n",
                "a1".repeat(32)
            )
        );
        assert_eq!(
            home.record_for("/etc/artel").accepted_settings(),
            Some(accepted)
        );
    }
}

#[test]
fn accepted_settings_are_open_to_the_owner_only() {
    let home = Home::create();
    let record = home.record_with_the_accepted_settings(&accepted_settings());
    let file = file_with_the_accepted_settings(&record);
    fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();

    record
        .keep_the_accepted_settings(&accepted_settings())
        .unwrap();

    assert_eq!(permissions_of(&file), 0o600);
    assert_eq!(permissions_of(record.directory()), 0o700);
}

#[test]
fn spoiled_file_with_the_accepted_settings_is_the_same_as_none() {
    let home = Home::create();
    let record = home.record_with_the_accepted_settings(&accepted_settings());
    let file = file_with_the_accepted_settings(&record);
    let written = fs::read_to_string(&file).unwrap();
    let files_sha256 = "a1".repeat(32);
    let shared_config_sha256 = "b2".repeat(32);

    for spoiled in [
        String::new(),
        "\n\n\n\n".to_owned(),
        written.trim_end().to_owned(),
        format!("{written}one more line\n"),
        written.replace("2026-12-30T07:26:10.226104Z", "yesterday"),
        written.replace(REVISION, ""),
        written.replace(REVISION, "--all"),
        written.replace(&files_sha256, "none"),
        written.replace(&shared_config_sha256, "NONE"),
        written.replace(&shared_config_sha256, &shared_config_sha256[1..]),
    ] {
        fs::write(&file, &spoiled).unwrap();
        assert_eq!(record.accepted_settings(), None, "{spoiled:?}");
    }
    fs::write(&file, [written.as_bytes(), b"\xff"].concat()).unwrap();
    assert_eq!(record.accepted_settings(), None);
}

#[test]
fn link_or_directory_in_place_of_the_accepted_settings_is_not_read_and_gives_way_to_them() {
    let home = Home::create();
    let record = home.record_with_the_accepted_settings(&accepted_settings());
    let file = file_with_the_accepted_settings(&record);
    let foreign_file = home.path().join("foreign");
    fs::copy(&file, &foreign_file).unwrap();
    let foreign_text = fs::read(&foreign_file).unwrap();
    let accepted_later = AcceptedSettings {
        accepted_at: "2026-12-31T00:00:00Z".parse().unwrap(),
        ..accepted_settings()
    };

    fs::remove_file(&file).unwrap();
    symlink(&foreign_file, &file).unwrap();
    assert_eq!(record.accepted_settings(), None);
    record.keep_the_accepted_settings(&accepted_later).unwrap();
    assert_eq!(record.accepted_settings(), Some(accepted_later.clone()));
    assert_eq!(fs::read(&foreign_file).unwrap(), foreign_text);

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    fs::write(file.join("inside"), "kept").unwrap();
    assert_eq!(record.accepted_settings(), None);
    record.keep_the_accepted_settings(&accepted_later).unwrap();

    assert_eq!(record.accepted_settings(), Some(accepted_later));
    assert_eq!(
        fs::read(file.with_added_extension("foreign").join("inside")).unwrap(),
        b"kept"
    );
}

#[test]
fn niceness_threshold_is_read_back_and_only_goes_down() {
    let home = Home::create();
    let record = home.record_for("/etc/artel");
    assert_eq!(record.niceness_threshold(), None);

    for (niceness_of_arteld, kept) in [(12, 12), (15, 12), (6, 6), (12, 6), (6, 6)] {
        assert_eq!(
            home.record_for("/etc/artel")
                .keep_the_least_niceness_threshold(niceness_of_arteld)
                .unwrap(),
            kept
        );
        assert_eq!(
            home.record_for("/etc/artel").niceness_threshold(),
            Some(kept)
        );
        assert_eq!(
            fs::read_to_string(file_with_the_niceness_threshold(&record)).unwrap(),
            format!("{kept}\n")
        );
    }
    assert_eq!(
        permissions_of(&file_with_the_niceness_threshold(&record)),
        0o600
    );
    assert_eq!(permissions_of(record.directory()), 0o700);
}

#[test]
fn spoiled_niceness_threshold_is_the_same_as_none() {
    let home = Home::create();
    let record = home.record_with_the_data_directory("/work/data");
    let file = file_with_the_niceness_threshold(&record);
    let foreign_file = home.path().join("foreign");
    fs::write(&foreign_file, "6\n").unwrap();

    for spoiled in ["", "\n", "6", "six\n", "6\n6\n", "5\n", "-20\n"] {
        fs::write(&file, spoiled).unwrap();
        assert_eq!(record.niceness_threshold(), None, "{spoiled:?}");
        assert_eq!(
            record.keep_the_least_niceness_threshold(12).unwrap(),
            12,
            "{spoiled:?}"
        );
        assert_eq!(record.niceness_threshold(), Some(12), "{spoiled:?}");
    }
    fs::remove_file(&file).unwrap();
    symlink(&foreign_file, &file).unwrap();
    assert_eq!(record.niceness_threshold(), None);
}

#[test]
fn keeper_note_is_read_back_and_disappears_when_it_is_removed() {
    let home = Home::create();
    let notes = home.record_for("/etc/artel").keeper_notes();
    let note = keeper_note();
    assert_eq!(notes.read().unwrap(), []);
    assert!(!notes.hold(&note));

    notes.write(&note).unwrap();

    let record = home.record_for("/etc/artel");
    let file = file_with_the_keeper_note(&record);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap(),
        json!({
            "pid": 4242,
            "started_at": "2026-12-31T07:26:10Z",
            "task": {"project": "web", "task": 1},
            "agent": "scripted",
        })
    );
    assert_eq!(permissions_of(&file), 0o600);
    assert_eq!(permissions_of(file.parent().unwrap()), 0o700);
    assert!(record.keeper_notes().hold(&note));
    assert_eq!(
        record.keeper_notes().read().unwrap(),
        std::slice::from_ref(&note)
    );

    record.keeper_notes().remove(&note).unwrap();

    assert!(!notes.hold(&note));
    assert_eq!(notes.read().unwrap(), []);
    notes.remove(&note).unwrap();
}

#[test]
fn notes_of_keepers_that_shared_a_pid_or_a_task_lie_beside_each_other() {
    let home = Home::create();
    let notes = home.record_for("/etc/artel").keeper_notes();
    let first = KeeperNote {
        agent: "one\nagent".to_owned(),
        ..keeper_note()
    };
    let with_the_same_pid = KeeperNote {
        started_at: "2026-12-31T08:00:00Z".parse().unwrap(),
        ..keeper_note()
    };
    let of_the_same_task = KeeperNote {
        pid: 4243,
        ..with_the_same_pid.clone()
    };

    for note in [&of_the_same_task, &with_the_same_pid, &first] {
        notes.write(note).unwrap();
    }
    assert_eq!(
        notes.read().unwrap(),
        [
            first.clone(),
            with_the_same_pid.clone(),
            of_the_same_task.clone()
        ]
    );

    notes.remove(&with_the_same_pid).unwrap();
    assert_eq!(notes.read().unwrap(), [first, of_the_same_task]);
}

#[test]
fn spoiled_keeper_note_is_not_read_and_stays_in_its_place() {
    let home = Home::create();
    let record = home.record_for("/etc/artel");
    let notes = record.keeper_notes();
    notes.write(&keeper_note()).unwrap();
    let file = file_with_the_keeper_note(&record);
    let written = fs::read_to_string(&file).unwrap();

    for spoiled in [
        String::new(),
        written[..written.len() / 2].to_owned(),
        written.replace("4242", "4243"),
        written.replace("07:26:10", "07:26:11"),
        written.replace("\"agent\"", "\"agents\""),
        written.replace("\"scripted\"", "null"),
    ] {
        fs::write(&file, &spoiled).unwrap();
        assert_eq!(notes.read().unwrap(), [], "{spoiled:?}");
        assert!(notes.hold(&keeper_note()), "{spoiled:?}");
        assert_eq!(
            notes.unreadable().unwrap(),
            names(["4242-1798701970"]),
            "{spoiled:?}"
        );
    }
}

#[test]
fn everything_beside_the_keeper_notes_is_unreadable_until_it_is_put_aside() {
    let home = Home::create();
    let notes = home.record_for("/etc/artel").keeper_notes();
    assert_eq!(notes.unreadable().unwrap(), BTreeSet::new());
    notes.write(&keeper_note()).unwrap();
    let place = notes.directory();
    let name_that_is_not_a_text = OsStr::from_bytes(b"not-\xff-a-text");
    fs::write(place.join("4243-1798701970"), "{").unwrap();
    fs::create_dir(place.join("directory")).unwrap();
    symlink(place.join("4242-1798701970"), place.join("link")).unwrap();
    fs::write(place.join(".half-written"), "{").unwrap();
    let mut unreadable = names(["4243-1798701970", "directory", "link"]);
    if fs::write(place.join(name_that_is_not_a_text), "").is_ok() {
        unreadable.insert(name_that_is_not_a_text.to_owned());
    }

    assert_eq!(notes.unreadable().unwrap(), unreadable);

    for name in &unreadable {
        notes.put_aside_the_unreadable(name).unwrap();
        notes.put_aside_the_unreadable(name).unwrap();
    }
    assert_eq!(notes.unreadable().unwrap(), BTreeSet::new());
    assert_eq!(notes.read().unwrap(), [keeper_note()]);
    assert_eq!(
        fs::read_to_string(place.join("4243-1798701970.foreign")).unwrap(),
        "{"
    );

    fs::write(place.join("4243-1798701970"), "[").unwrap();
    assert_eq!(notes.unreadable().unwrap(), names(["4243-1798701970"]));
}

#[test]
fn item_of_the_lost_keepers_names_them_and_not_the_order_they_were_found_in() {
    let first = keeper_note();
    let second = KeeperNote {
        pid: 4243,
        ..keeper_note()
    };
    let both = LostKeeperNotes::found(vec![first.clone(), second.clone()], BTreeSet::new());
    let mut added_one_by_one = LostKeeperNotes::default();
    assert!(added_one_by_one.is_empty());
    for note in [&second, &first, &second] {
        added_one_by_one.add(note.clone());
    }

    assert_eq!(added_one_by_one.readable(), [second, first.clone()]);
    assert_eq!(added_one_by_one.item(), both.item());
    for others in [
        LostKeeperNotes::found(vec![first.clone()], BTreeSet::new()),
        LostKeeperNotes::found(vec![first], names(["4243-1798701970.json"])),
        LostKeeperNotes::found(Vec::new(), names(["4243-1798701970.json"])),
    ] {
        assert!(!others.is_empty());
        assert_ne!(others.item(), both.item());
    }
}

#[test]
fn lost_keepers_affect_their_projects_and_the_processes_started_after_them() {
    let of_another_project = KeeperNote {
        started_at: "2026-12-31T08:00:00Z".parse().unwrap(),
        task: TaskAddress {
            project: "docs".to_owned(),
            task: 7,
        },
        ..keeper_note()
    };
    let before_both = "2026-12-31T07:26:09Z".parse().unwrap();
    let with_the_first = keeper_note().started_at;

    let readable = LostKeeperNotes::found(
        vec![of_another_project.clone(), keeper_note()],
        BTreeSet::new(),
    );
    assert_eq!(
        readable.affected_projects(),
        AffectedProjects::Only(["docs", "web"].map(str::to_owned).into())
    );
    assert!(!readable.may_have_left_a_process_started_at(before_both));
    assert!(readable.may_have_left_a_process_started_at(with_the_first));

    let one_is_unreadable =
        LostKeeperNotes::found(vec![of_another_project], names(["4243-1798701970"]));
    assert_eq!(
        one_is_unreadable.affected_projects(),
        AffectedProjects::Every
    );
    assert!(one_is_unreadable.may_have_left_a_process_started_at(before_both));
}

#[test]
fn keeper_note_that_cannot_be_written_or_read_names_the_place() {
    let home = Home::create();
    let record = home.record_with_the_data_directory("/work/data");
    let notes = record.keeper_notes();
    fs::write(notes.directory(), "not a directory").unwrap();

    let file = file_with_the_keeper_note(&record);
    let not_written = notes.write(&keeper_note()).unwrap_err().to_string();
    let not_read = notes.read().unwrap_err().to_string();

    assert!(
        not_written.starts_with(&format!("record of arteld {}: ", file.display())),
        "{not_written}"
    );
    assert!(
        not_read.starts_with(&format!(
            "record of arteld {}: ",
            notes.directory().display()
        )),
        "{not_read}"
    );
}
