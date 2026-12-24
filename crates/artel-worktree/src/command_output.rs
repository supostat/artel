use std::fs::{File, OpenOptions};
use std::io::{self, Read};

use tempfile::NamedTempFile;

pub struct CommandOutput {
    file: NamedTempFile,
}

impl CommandOutput {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            file: NamedTempFile::new()?,
        })
    }

    pub fn writer(&self) -> io::Result<File> {
        OpenOptions::new().append(true).open(self.file.path())
    }

    pub fn written_so_far(&self) -> io::Result<String> {
        let length_when_the_command_ended = self.file.as_file().metadata()?.len();
        let mut written = Vec::new();
        self.file
            .as_file()
            .take(length_when_the_command_ended)
            .read_to_end(&mut written)?;
        Ok(String::from_utf8_lossy(&written).into_owned())
    }
}
