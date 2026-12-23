use super::{DataDirectory, DataDirectoryError};

const COMMIT_MESSAGE: &str = "Record configuration changes";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRevision {
    commit: String,
}

impl ConfigRevision {
    pub fn record(data_directory: &DataDirectory) -> Result<Self, DataDirectoryError> {
        data_directory.git(&["add", "--all"])?;
        let uncommitted_changes = data_directory.git(&["status", "--porcelain"])?;
        if !uncommitted_changes.is_empty() {
            data_directory.git(&["commit", "--quiet", "--message", COMMIT_MESSAGE])?;
        }
        let head = data_directory.git(&["rev-parse", "HEAD"])?;
        Ok(Self {
            commit: head.trim().to_owned(),
        })
    }

    pub fn commit(&self) -> &str {
        &self.commit
    }
}
