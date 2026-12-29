use std::fs;
use std::io;
use std::path::Path;

use crate::data_directory::AcceptedFiles;

#[derive(Debug, Clone, Copy)]
pub(super) enum InstructionSource<'files> {
    AcceptedFiles(&'files AcceptedFiles),
    FilesOfTheHuman,
}

impl InstructionSource<'_> {
    pub(super) fn text_of(self, file: &Path) -> io::Result<String> {
        match self {
            Self::AcceptedFiles(accepted_files) => accepted_files
                .text_of(file)?
                .map(str::to_owned)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::NotFound,
                        "no such file, or the git rules of the data directory exclude it",
                    )
                }),
            Self::FilesOfTheHuman => fs::read_to_string(file),
        }
    }
}
