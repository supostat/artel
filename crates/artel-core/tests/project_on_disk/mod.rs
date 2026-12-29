#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use artel_core::daemon_record::DaemonRecord;
use artel_core::data_directory::{DataDirectory, ProjectDirectory};
use artel_core::journal::{Journal, JournalError};
use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;
use tempfile::TempDir;

const PROJECT: &str = "demo";
const BEGUN_AT: &str = "2026-12-20T09:00:00Z";

pub struct ProjectOnDisk {
    temporary_directory: TempDir,
    pub directory: ProjectDirectory,
}

impl ProjectOnDisk {
    pub fn create() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let data_directory =
            DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
        let project = Self {
            directory: data_directory.project_directory(PROJECT).unwrap(),
            temporary_directory,
        };
        project.accept_the_data_directory();
        project.begin_journal_at(BEGUN_AT);
        project
    }

    pub fn accept_the_data_directory(&self) {
        self.daemon_record()
            .keep_the_data_directory(&self.temporary_directory.path().join("data"))
            .unwrap();
    }

    pub fn begin_journal_at(&self, begun_at: &str) -> Journal {
        Journal::begin(&self.directory, &self.daemon_record(), time(begun_at)).unwrap()
    }

    pub fn open_journal_at(&self, opened_at: &str) -> Journal {
        let journal = self.try_to_open_journal_at(opened_at).unwrap();
        self.accept_the_data_directory();
        journal
    }

    pub fn try_to_open_journal_at(&self, opened_at: &str) -> Result<Journal, JournalError> {
        Journal::open(&self.directory, &self.daemon_record(), time(opened_at))
    }

    pub fn daemon_record(&self) -> DaemonRecord {
        DaemonRecord::read(
            &self.temporary_directory.path().join("config"),
            &self.temporary_directory.path().join("home"),
        )
        .unwrap()
    }

    pub fn journal_end(&self) -> PathBuf {
        self.daemon_record().end_of_the_journal(PROJECT)
    }

    pub fn day_file(&self, day: &str) -> PathBuf {
        self.directory
            .journal_directory()
            .join(format!("{day}.jsonl"))
    }

    pub fn ledger(&self, day: &str) -> PathBuf {
        self.day_file(day).with_extension("ledger")
    }

    pub fn leave_the_journal_of_an_arteld_without_a_ledger(&self) {
        self.remove_the_ledgers();
        fs::remove_dir_all(self.daemon_record().directory()).unwrap();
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
