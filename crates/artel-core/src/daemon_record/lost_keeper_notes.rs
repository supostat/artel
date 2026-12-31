use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};

use jiff::Timestamp;

use super::keeper_note::KeeperNote;
use crate::fingerprint::Fingerprint;
use crate::unaccepted_files::AffectedProjects;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LostKeeperNotes {
    readable: Vec<KeeperNote>,
    unreadable: BTreeSet<OsString>,
}

impl LostKeeperNotes {
    pub fn found(readable: Vec<KeeperNote>, unreadable: BTreeSet<OsString>) -> Self {
        Self {
            readable,
            unreadable,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.readable.is_empty() && self.unreadable.is_empty()
    }

    pub fn add(&mut self, note: KeeperNote) {
        if !self.readable.contains(&note) {
            self.readable.push(note);
        }
    }

    pub fn readable(&self) -> &[KeeperNote] {
        &self.readable
    }

    pub fn unreadable(&self) -> impl Iterator<Item = &OsStr> {
        self.unreadable.iter().map(OsString::as_os_str)
    }

    pub fn item(&self) -> u64 {
        let names: BTreeSet<OsString> = self
            .readable
            .iter()
            .map(|note| note.name_of_the_file().into())
            .chain(self.unreadable.iter().cloned())
            .collect();
        let listed: Vec<u8> = names
            .iter()
            .flat_map(|name| [name.as_encoded_bytes(), b"\n"].concat())
            .collect();
        Fingerprint::of(&listed).exact_in_every_json_reader()
    }

    pub fn affected_projects(&self) -> AffectedProjects {
        if self.unreadable.is_empty() {
            AffectedProjects::Only(
                self.readable
                    .iter()
                    .map(|note| note.task.project.clone())
                    .collect(),
            )
        } else {
            AffectedProjects::Every
        }
    }

    pub fn may_have_left_a_process_started_at(&self, started_at: Timestamp) -> bool {
        !self.unreadable.is_empty()
            || self
                .readable
                .iter()
                .any(|note| note.started_at <= started_at)
    }
}
