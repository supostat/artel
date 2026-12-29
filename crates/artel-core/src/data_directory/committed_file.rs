use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use super::FoundFile;

const MODE_OF_A_FILE: &str = "100644";
const MODE_OF_A_PROGRAM: &str = "100755";
const MODE_OF_A_LINK: &str = "120000";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommittedFile {
    pub(super) mode: String,
    pub(crate) object: String,
}

impl CommittedFile {
    pub(super) fn file(object: String, executable: bool) -> Self {
        let mode = if executable {
            MODE_OF_A_PROGRAM
        } else {
            MODE_OF_A_FILE
        };
        Self {
            mode: mode.to_owned(),
            object,
        }
    }

    pub(super) fn link(object: String) -> Self {
        Self {
            mode: MODE_OF_A_LINK.to_owned(),
            object,
        }
    }

    pub(super) fn found_with(&self, content: Vec<u8>) -> FoundFile {
        if self.mode == MODE_OF_A_LINK {
            return FoundFile::Link {
                target: PathBuf::from(OsString::from_vec(content)),
            };
        }
        FoundFile::with_content(content, self.mode == MODE_OF_A_PROGRAM)
    }
}
