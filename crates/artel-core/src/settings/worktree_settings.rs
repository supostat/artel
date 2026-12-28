use std::time::Duration;

use toml::Table;

use super::{CopyTerm, SettingsError, StackStateCommands, TableReader};

const DEFAULT_SCRIPT_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq)]
pub(super) struct WorktreeSettings {
    pub(super) section_for_the_copies: Table,
    pub(super) script_timeout: Duration,
    pub(super) copy_term: Option<CopyTerm>,
    pub(super) stack_state_commands: Option<StackStateCommands>,
}

impl Default for WorktreeSettings {
    fn default() -> Self {
        Self {
            section_for_the_copies: Table::new(),
            script_timeout: DEFAULT_SCRIPT_TIMEOUT,
            copy_term: None,
            stack_state_commands: None,
        }
    }
}

impl WorktreeSettings {
    pub(super) fn read(worktree_section: Option<TableReader<'_>>) -> Result<Self, SettingsError> {
        let Some(mut worktree_section) = worktree_section else {
            return Ok(Self::default());
        };
        Ok(Self {
            script_timeout: worktree_section
                .take_time_limit("timeout")?
                .unwrap_or(DEFAULT_SCRIPT_TIMEOUT),
            copy_term: worktree_section.take_copy_term("keep_days")?,
            stack_state_commands: StackStateCommands::read(&mut worktree_section)?,
            section_for_the_copies: worktree_section.into_fields_of_this_stage()?,
        })
    }
}
