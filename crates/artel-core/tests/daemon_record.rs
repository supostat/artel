use std::fs::{self, Permissions};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use artel_core::daemon_record::DaemonRecord;
use tempfile::TempDir;

const SHA256_OF_ETC_ARTEL: &str =
    "c5d5195b4505ded7a812edd01ff1da6018276522f32e09d14e791f4a94103da0";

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
}

fn file_with_the_data_directory(record: &DaemonRecord) -> PathBuf {
    record.directory().join("data-directory")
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
