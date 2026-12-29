use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{CommittedFile, DataDirectoryError};
use crate::fingerprint::Fingerprint;
use crate::regular_file::regular_file_at;

pub(super) const LARGEST_READ_FILE_IN_BYTES: u64 = 1024 * 1024;
const BYTES_HASHED_AT_ONCE: usize = 64 * 1024;
const OWNER_MAY_EXECUTE: u32 = 0o100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundFile {
    Read { content: Vec<u8>, executable: bool },
    TooLarge { sha256: String, executable: bool },
    Link { target: PathBuf },
    NotOpened { reason: String },
}

impl FoundFile {
    pub(crate) fn at(path: &Path) -> Option<Self> {
        let found = fs::symlink_metadata(path).and_then(|metadata| {
            if metadata.is_symlink() {
                Self::behind_the_link(path)
            } else {
                Self::read_from(path)
            }
        });
        match found {
            Ok(file) => Some(file),
            Err(source) if source.kind() == io::ErrorKind::NotFound => None,
            Err(source) => Some(Self::not_opened(&source)),
        }
    }

    pub(super) fn not_opened(source: &io::Error) -> Self {
        Self::NotOpened {
            reason: source.to_string(),
        }
    }

    fn behind_the_link(link: &Path) -> io::Result<Self> {
        let leads_to_a_file = fs::metadata(link).is_ok_and(|metadata| !metadata.is_dir());
        if leads_to_a_file {
            return Self::read_from(link);
        }
        Ok(Self::Link {
            target: fs::read_link(link)?,
        })
    }

    fn read_from(path: &Path) -> io::Result<Self> {
        let mut file = regular_file_at(path)?;
        let executable = file.metadata()?.permissions().mode() & OWNER_MAY_EXECUTE != 0;
        let mut content = Vec::new();
        (&mut file)
            .take(LARGEST_READ_FILE_IN_BYTES + 1)
            .read_to_end(&mut content)?;
        if fits_in_memory(&content) {
            return Ok(Self::Read {
                content,
                executable,
            });
        }
        let sha256 = sha256_of_everything_in(&mut content.chain(file), &mut io::sink())?;
        Ok(Self::TooLarge { sha256, executable })
    }

    pub(crate) fn text(&self) -> io::Result<&str> {
        match self {
            Self::Read { content, .. } => str::from_utf8(content)
                .map_err(|source| io::Error::new(io::ErrorKind::InvalidData, source)),
            Self::TooLarge { .. } => Err(io::Error::other(
                "it is larger than 1 MiB, and settings are read only from smaller files",
            )),
            Self::Link { target } => Err(io::Error::other(format!(
                "it is a link to {}, which is not a file",
                target.display()
            ))),
            Self::NotOpened { reason } => Err(io::Error::other(reason.clone())),
        }
    }

    pub(crate) fn sha256(&self) -> Option<String> {
        match self {
            Self::Read { content, .. } => Some(Fingerprint::of(content).to_string()),
            Self::TooLarge { sha256, .. } => Some(sha256.clone()),
            Self::Link { .. } | Self::NotOpened { .. } => None,
        }
    }

    pub(super) fn with_content(content: Vec<u8>, executable: bool) -> Self {
        if fits_in_memory(&content) {
            Self::Read {
                content,
                executable,
            }
        } else {
            Self::TooLarge {
                sha256: Fingerprint::of(&content).to_string(),
                executable,
            }
        }
    }

    pub(crate) fn description(&self) -> Vec<u8> {
        match self {
            Self::Read {
                content,
                executable,
            } => format!("file {executable} {}", Fingerprint::of(content)).into_bytes(),
            Self::TooLarge { sha256, executable } => {
                format!("file {executable} {sha256}").into_bytes()
            }
            Self::Link { target } => [b"link ", target.as_os_str().as_bytes()].concat(),
            Self::NotOpened { reason } => format!("not opened {reason}").into_bytes(),
        }
    }

    pub(super) fn obstacle_to_the_files_beneath(&self, path: &Path) -> io::Error {
        let path = path.display();
        io::Error::other(match self {
            Self::Read { .. } | Self::TooLarge { .. } => format!("{path} is not a directory"),
            Self::Link { target } => format!(
                "{path} is a link to {}, and settings are not read through a link to a directory",
                target.display()
            ),
            Self::NotOpened { reason } => format!("{path}: {reason}"),
        })
    }

    pub(crate) fn to_commit(
        &self,
        object_with: impl FnOnce(&[u8]) -> Result<String, DataDirectoryError>,
        object_with_the_large_file: impl FnOnce(&str) -> Result<String, DataDirectoryError>,
    ) -> Result<Option<CommittedFile>, DataDirectoryError> {
        Ok(match self {
            Self::Read {
                content,
                executable,
            } => Some(CommittedFile::file(object_with(content)?, *executable)),
            Self::TooLarge { sha256, executable } => Some(CommittedFile::file(
                object_with_the_large_file(sha256)?,
                *executable,
            )),
            Self::Link { target } => Some(CommittedFile::link(object_with(
                target.as_os_str().as_bytes(),
            )?)),
            Self::NotOpened { .. } => None,
        })
    }

    pub(super) fn content_kept_in_memory(&self) -> Option<&[u8]> {
        match self {
            Self::Read { content, .. } => Some(content),
            Self::Link { target } => Some(target.as_os_str().as_bytes()),
            Self::TooLarge { .. } | Self::NotOpened { .. } => None,
        }
    }
}

fn fits_in_memory(content: &[u8]) -> bool {
    content.len() as u64 <= LARGEST_READ_FILE_IN_BYTES
}

pub(super) fn copy_with_sha256(path: &Path, receiver: &mut impl Write) -> io::Result<String> {
    sha256_of_everything_in(&mut regular_file_at(path)?, receiver)
}

fn sha256_of_everything_in(
    source: &mut impl Read,
    receiver: &mut impl Write,
) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; BYTES_HASHED_AT_ONCE];
    loop {
        let length = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(length) => length,
            Err(source) if source.kind() == io::ErrorKind::Interrupted => continue,
            Err(source) => return Err(source),
        };
        hasher.update(&buffer[..length]);
        receiver.write_all(&buffer[..length])?;
    }
    Ok(Fingerprint::from(hasher).to_string())
}
