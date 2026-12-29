use std::fs;
use std::io::{self, Read};
use std::path::Path;

use super::JournalError;
use crate::regular_file::regular_file_at;

#[derive(Default)]
pub(super) struct FileInPlace {
    content: Option<Vec<u8>>,
    is_something_else: bool,
}

impl FileInPlace {
    pub(super) fn at(path: &Path) -> Result<Self, JournalError> {
        let is_something_else = match fs::symlink_metadata(path) {
            Ok(metadata) => !metadata.is_file(),
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(JournalError::io(path)(source)),
        };
        let mut content = Vec::new();
        match regular_file_at(path).and_then(|mut file| file.read_to_end(&mut content)) {
            Ok(_) => Ok(Self {
                content: Some(content),
                is_something_else,
            }),
            Err(source)
                if is_something_else || source.kind() == io::ErrorKind::PermissionDenied =>
            {
                Ok(Self {
                    content: None,
                    is_something_else: true,
                })
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(JournalError::io(path)(source)),
        }
    }

    pub(super) fn content(&self) -> Option<&[u8]> {
        self.content.as_deref()
    }

    pub(super) fn into_content(self) -> Option<Vec<u8>> {
        self.content
    }

    pub(super) fn is_something_else(&self) -> bool {
        self.is_something_else
    }

    pub(super) fn is_unreadable(&self) -> bool {
        self.content.is_none() && self.is_something_else
    }

    pub(super) fn is_absent(&self) -> bool {
        self.content.is_none() && !self.is_something_else
    }

    pub(super) fn lines(&self) -> Vec<&[u8]> {
        self.content()
            .unwrap_or_default()
            .split_inclusive(|byte| *byte == b'\n')
            .collect()
    }

    pub(super) fn drop_the_torn_end(&mut self) -> Option<u64> {
        let content = self.content.as_mut()?;
        let length_of_the_whole_lines = content
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |last_newline| last_newline + 1);
        let dropped_bytes = (content.len() - length_of_the_whole_lines) as u64;
        content.truncate(length_of_the_whole_lines);
        (dropped_bytes > 0).then_some(dropped_bytes)
    }

    pub(super) fn complete_the_last_line(&mut self, lines: &[String]) -> bool {
        let Some(last_line) = lines.last().filter(|_| !self.is_something_else) else {
            return false;
        };
        let whole_content = lines.concat().into_bytes();
        let content = self.content().unwrap_or_default();
        let lacks_only_the_last_line = content.len() < whole_content.len()
            && content.len() >= whole_content.len() - last_line.len()
            && whole_content.starts_with(content);
        if lacks_only_the_last_line {
            self.content = Some(whole_content);
        }
        lacks_only_the_last_line
    }
}
