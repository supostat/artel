use std::collections::BTreeSet;
use std::fs::{self, Permissions};
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use jiff::civil::Date;

use super::JournalError;
use super::appended_file::AppendedFile;
use super::file_in_place::FileInPlace;
use super::file_stamp::FileStamp;
use super::put_aside::put_aside;
use super::stamps_of_the_day::StampsOfTheDay;
use super::written_event::WrittenEvent;

const DAY_FILE: &str = "jsonl";
const LEDGER: &str = "ledger";
const FOREIGN: &str = "foreign";
const PERMISSIONS_BEFORE_THE_UMASK: u32 = 0o666;

#[derive(Debug, Clone)]
pub(super) struct DayFiles {
    day: Date,
    journal_directory: PathBuf,
}

impl DayFiles {
    pub(super) fn of_day(journal_directory: &Path, day: Date) -> Self {
        Self {
            day,
            journal_directory: journal_directory.to_owned(),
        }
    }

    pub(super) fn days_on_the_disk(
        journal_directory: &Path,
    ) -> Result<BTreeSet<Date>, JournalError> {
        let entries =
            fs::read_dir(journal_directory).map_err(JournalError::io(journal_directory))?;
        let mut days = BTreeSet::new();
        for entry in entries {
            let name = entry
                .map_err(JournalError::io(journal_directory))?
                .file_name();
            days.extend(name.to_str().and_then(day_named_by));
        }
        Ok(days)
    }

    pub(super) fn day(&self) -> Date {
        self.day
    }

    pub(super) fn name_of_the_day_file(&self) -> String {
        name_of(self.day, DAY_FILE)
    }

    pub(super) fn name_of_the_ledger(&self) -> String {
        name_of(self.day, LEDGER)
    }

    pub(super) fn day_file(&self) -> PathBuf {
        self.journal_directory.join(self.name_of_the_day_file())
    }

    pub(super) fn ledger(&self) -> PathBuf {
        self.journal_directory.join(self.name_of_the_ledger())
    }

    pub(super) fn stamps(&self) -> Result<StampsOfTheDay, JournalError> {
        Ok(StampsOfTheDay {
            ledger: FileStamp::of(&self.ledger())?,
            day_file: FileStamp::of(&self.day_file())?,
        })
    }

    pub(super) fn append(
        &self,
        written: &WrittenEvent,
        earlier: Option<StampsOfTheDay>,
    ) -> Result<Option<StampsOfTheDay>, JournalError> {
        let record = written.record_of_the_ledger();
        let line = written.line_of_the_day_file();
        let mut ledger = AppendedFile::open(&self.ledger())?;
        ledger.append(record.as_bytes())?;
        AppendedFile::open(&self.day_file())
            .and_then(|mut day_file| day_file.append(line.as_bytes()))
            .inspect_err(|_| ledger.take_back())?;
        Ok(self.stamps().ok().zip(earlier).and_then(|(now, earlier)| {
            now.show_only_the_bytes_written_after(earlier, record.len(), line.len())
                .then_some(now)
        }))
    }

    pub(super) fn write_anew(
        &self,
        events: &[WrittenEvent],
    ) -> Result<Option<StampsOfTheDay>, JournalError> {
        fs::create_dir_all(&self.journal_directory)
            .map_err(JournalError::io(&self.journal_directory))?;
        let records: String = events
            .iter()
            .map(WrittenEvent::record_of_the_ledger)
            .collect();
        let lines: String = events
            .iter()
            .map(WrittenEvent::line_of_the_day_file)
            .collect();
        let ledger = self.replace(&self.ledger(), &records)?;
        let day_file = self.replace(&self.day_file(), &lines)?;
        Ok(ledger
            .zip(day_file)
            .map(|(ledger, day_file)| StampsOfTheDay {
                ledger: Some(ledger),
                day_file: Some(day_file),
            }))
    }

    pub(super) fn keep_foreign_lines(&self, lines: &[u8]) -> Result<(), JournalError> {
        if lines.is_empty() {
            return Ok(());
        }
        let path = self.journal_directory.join(name_of(self.day, FOREIGN));
        clear_of_everything_but_a_file(&path)?;
        AppendedFile::open(&path)?.append(lines)
    }

    pub(super) fn put_aside_everything_but_files(&self) -> Result<(), JournalError> {
        clear_of_everything_but_a_file(&self.ledger())?;
        clear_of_everything_but_a_file(&self.day_file())
    }

    fn replace(&self, path: &Path, content: &str) -> Result<Option<FileStamp>, JournalError> {
        let stamp_before_reading = FileStamp::of(path)?;
        let found = FileInPlace::at(path)?;
        if found.content() == Some(content.as_bytes()) && !found.is_something_else() {
            return Ok(stamp_before_reading);
        }
        let written = tempfile::Builder::new()
            .permissions(Permissions::from_mode(PERMISSIONS_BEFORE_THE_UMASK))
            .tempfile_in(&self.journal_directory)
            .and_then(|mut file| {
                file.write_all(content.as_bytes())?;
                file.persist(path)
                    .map_err(|failure| failure.error)?
                    .metadata()
            })
            .map_err(JournalError::io(path))?;
        Ok(FileStamp::of(path)?
            .filter(|stamp| stamp.inode == written.ino() && stamp.length == content.len() as u64))
    }
}

fn clear_of_everything_but_a_file(path: &Path) -> Result<(), JournalError> {
    if FileInPlace::at(path)?.is_something_else() {
        put_aside(path, &path.with_added_extension(FOREIGN))?;
    }
    Ok(())
}

fn name_of(day: Date, extension: &str) -> String {
    format!("{day}.{extension}")
}

fn day_named_by(name: &str) -> Option<Date> {
    let (day, extension) = name.split_once('.')?;
    let day = day.parse().ok()?;
    [DAY_FILE, LEDGER]
        .into_iter()
        .any(|known_extension| known_extension == extension && name_of(day, extension) == name)
        .then_some(day)
}
