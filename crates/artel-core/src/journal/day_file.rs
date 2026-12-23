use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use artel_proto::Event;
use jiff::civil::Date;

use super::JournalError;

const EXTENSION: &str = "jsonl";

pub(super) struct DayFile {
    day: Date,
    path: PathBuf,
}

impl DayFile {
    pub(super) fn of_day(journal_directory: &Path, day: Date) -> Self {
        Self {
            day,
            path: journal_directory.join(file_name_of(day)),
        }
    }

    pub(super) fn list_in_day_order(journal_directory: &Path) -> Result<Vec<Self>, JournalError> {
        let entries =
            fs::read_dir(journal_directory).map_err(JournalError::io(journal_directory))?;
        let mut day_files = Vec::new();
        for entry in entries {
            let path = entry.map_err(JournalError::io(journal_directory))?.path();
            if let Some(day) = day_named_by(&path) {
                day_files.push(Self { day, path });
            }
        }
        day_files.sort_by_key(|day_file| day_file.day);
        Ok(day_files)
    }

    pub(super) fn day(&self) -> Date {
        self.day
    }

    pub(super) fn file_name(&self) -> String {
        file_name_of(self.day)
    }

    pub(super) fn append(&self, event: &Event) -> Result<(), JournalError> {
        let mut line =
            serde_json::to_string(event).map_err(|source| JournalError::UnwritableEvent {
                sequence_number: event.sequence_number,
                source,
            })?;
        line.push('\n');
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut file| file.write_all(line.as_bytes()))
            .map_err(JournalError::io(&self.path))
    }

    pub(super) fn events(&self) -> Result<Vec<Event>, JournalError> {
        let content = fs::read_to_string(&self.path).map_err(JournalError::io(&self.path))?;
        content
            .split_inclusive('\n')
            .enumerate()
            .map(|(index, line)| self.event_on_line(index + 1, line))
            .collect()
    }

    pub(super) fn first_sequence_number(&self) -> Result<Option<u64>, JournalError> {
        let file = File::open(&self.path).map_err(JournalError::io(&self.path))?;
        let mut first_line = String::new();
        BufReader::new(file)
            .read_line(&mut first_line)
            .map_err(JournalError::io(&self.path))?;
        if first_line.is_empty() {
            return Ok(None);
        }
        let first_event = self.event_on_line(1, &first_line)?;
        Ok(Some(first_event.sequence_number))
    }

    pub(super) fn drop_torn_line(&self) -> Result<Option<u64>, JournalError> {
        let content = fs::read(&self.path).map_err(JournalError::io(&self.path))?;
        let complete_lines_length = content
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |last_newline| last_newline + 1);
        let dropped_bytes = (content.len() - complete_lines_length) as u64;
        if dropped_bytes == 0 {
            return Ok(None);
        }
        OpenOptions::new()
            .write(true)
            .open(&self.path)
            .and_then(|file| file.set_len(complete_lines_length as u64))
            .map_err(JournalError::io(&self.path))?;
        Ok(Some(dropped_bytes))
    }

    fn event_on_line(&self, line_number: usize, line: &str) -> Result<Event, JournalError> {
        let Some(complete_line) = line.strip_suffix('\n') else {
            return Err(JournalError::TornLine {
                path: self.path.clone(),
            });
        };
        serde_json::from_str(complete_line).map_err(|source| JournalError::MalformedLine {
            path: self.path.clone(),
            line_number,
            source,
        })
    }
}

fn file_name_of(day: Date) -> String {
    format!("{day}.{EXTENSION}")
}

fn day_named_by(path: &Path) -> Option<Date> {
    if path.extension()? != EXTENSION {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}
