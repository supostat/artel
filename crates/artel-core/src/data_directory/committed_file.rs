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
}
