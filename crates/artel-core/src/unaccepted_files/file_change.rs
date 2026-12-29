use std::os::unix::ffi::OsStrExt;

use super::line_difference::{DifferenceLine, difference_between};
use super::place_of_the_file::PlaceOfTheFile;
use crate::data_directory::FoundFile;
use crate::fingerprint::Fingerprint;
use crate::visible_line::visible_line;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FileChange {
    pub(super) place: PlaceOfTheFile,
    pub(super) accepted: Option<FoundFile>,
    pub(super) found: Option<FoundFile>,
}

impl FileChange {
    pub(super) fn name(&self) -> String {
        visible_line(self.place.name().as_os_str().as_bytes())
    }

    pub(super) fn summary(&self) -> String {
        let name = self.name();
        match (&self.accepted, &self.found) {
            (Some(accepted), Some(found)) => {
                match (unusual_kind_of(accepted), unusual_kind_of(found)) {
                    (None, None) => format!("changed {name}"),
                    (before, after) => format!(
                        "changed {name}: it was {}, it became {}",
                        before.unwrap_or_else(usual_kind),
                        after.unwrap_or_else(usual_kind)
                    ),
                }
            }
            (None, Some(found)) => match unusual_kind_of(found) {
                None => format!("added {name}"),
                Some(kind) => format!("added {name}: it is {kind}"),
            },
            (_, None) => format!("removed {name}"),
        }
    }

    pub(super) fn has_a_file_too_large_to_compare(&self) -> bool {
        [&self.accepted, &self.found]
            .into_iter()
            .any(|file| matches!(file, Some(FoundFile::TooLarge { .. })))
    }

    pub(super) fn difference(&self) -> Vec<DifferenceLine<'_>> {
        difference_between(
            text_to_compare(self.accepted.as_ref()),
            text_to_compare(self.found.as_ref()),
        )
    }

    pub(super) fn fingerprint(&self) -> Fingerprint {
        let mut described = self.place.in_a_snapshot().as_os_str().as_bytes().to_vec();
        for file in [&self.accepted, &self.found] {
            described.push(0);
            described.extend(description_for_the_fingerprint(file.as_ref()));
        }
        Fingerprint::of(&described)
    }
}

fn text_to_compare(file: Option<&FoundFile>) -> &[u8] {
    match file {
        Some(FoundFile::Read { content, .. }) => content,
        _ => &[],
    }
}

fn usual_kind() -> String {
    "a file".to_owned()
}

fn unusual_kind_of(file: &FoundFile) -> Option<String> {
    match file {
        FoundFile::Read {
            executable: false, ..
        } => None,
        FoundFile::Read {
            executable: true, ..
        } => Some("a program".to_owned()),
        FoundFile::TooLarge { sha256, executable } => {
            let kind = if *executable { "program" } else { "file" };
            Some(format!("a {kind} larger than 1 MiB with sha256 {sha256}"))
        }
        FoundFile::Link { target } => Some(format!(
            "a link to {}",
            visible_line(target.as_os_str().as_bytes())
        )),
        FoundFile::NotOpened { reason } => Some(format!("not readable ({reason})")),
    }
}

fn description_for_the_fingerprint(file: Option<&FoundFile>) -> Vec<u8> {
    match file {
        None => b"nothing".to_vec(),
        Some(FoundFile::Read {
            content,
            executable,
        }) => format!("file {executable} {}", Fingerprint::of(content)).into_bytes(),
        Some(FoundFile::TooLarge { sha256, executable }) => {
            format!("file {executable} {sha256}").into_bytes()
        }
        Some(FoundFile::Link { target }) => [b"link ", target.as_os_str().as_bytes()].concat(),
        Some(FoundFile::NotOpened { reason }) => format!("not opened {reason}").into_bytes(),
    }
}
