use std::fs;
use std::path::PathBuf;

use artel_core::data_directory::{DataDirectory, ProjectDirectory};
use artel_core::journal::Journal;
use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;
use tempfile::TempDir;

pub struct ProjectOnDisk {
    _temporary_directory: TempDir,
    pub directory: ProjectDirectory,
}

impl ProjectOnDisk {
    pub fn create() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let data_directory = DataDirectory::initialize(temporary_directory.path()).unwrap();
        Self {
            directory: data_directory.project_directory("demo").unwrap(),
            _temporary_directory: temporary_directory,
        }
    }

    pub fn open_journal_at(&self, opened_at: &str) -> Journal {
        Journal::open(&self.directory, time(opened_at)).unwrap()
    }

    pub fn day_file(&self, day: &str) -> PathBuf {
        self.directory
            .journal_directory()
            .join(format!("{day}.jsonl"))
    }

    pub fn remove_the_ledgers(&self) {
        for name in self.names_in_the_journal_directory() {
            if name.ends_with(".ledger") {
                fs::remove_file(self.directory.journal_directory().join(name)).unwrap();
            }
        }
    }

    pub fn names_in_the_journal_directory(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.directory.journal_directory())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

pub fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

pub fn agent_message_at(text: &str) -> Occurrence {
    Occurrence::new(time(text), EventKind::AgentMessage)
}
