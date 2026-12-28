use super::{SettingsError, TableReader};

const SNAPSHOT: &str = "snapshot";
const RESTORE: &str = "restore";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackStateCommands {
    snapshot: Vec<String>,
    restore: Vec<String>,
}

impl StackStateCommands {
    pub(super) fn read(
        worktree_section: &mut TableReader<'_>,
    ) -> Result<Option<Self>, SettingsError> {
        let snapshot = worktree_section.take_texts(SNAPSHOT)?.unwrap_or_default();
        let restore = worktree_section.take_texts(RESTORE)?.unwrap_or_default();
        match (snapshot.is_empty(), restore.is_empty()) {
            (true, true) => Ok(None),
            (false, false) => Ok(Some(Self { snapshot, restore })),
            (false, true) => Err(SettingsError::StackStateNeedsBothFields {
                location: worktree_section.location_of(SNAPSHOT),
                missing: RESTORE,
            }),
            (true, false) => Err(SettingsError::StackStateNeedsBothFields {
                location: worktree_section.location_of(RESTORE),
                missing: SNAPSHOT,
            }),
        }
    }

    pub fn snapshot(&self) -> &[String] {
        &self.snapshot
    }

    pub fn restore(&self) -> &[String] {
        &self.restore
    }
}
