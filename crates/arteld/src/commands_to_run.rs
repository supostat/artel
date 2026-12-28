use std::path::{Path, PathBuf};

use artel_agents::Launcher;
use artel_core::environment::ListedEnvironment;

use crate::command_time_limit::CommandTimeLimit;

pub struct CommandsToRun {
    pub commands: Vec<String>,
    pub directory: PathBuf,
    pub environment: ListedEnvironment,
    pub time_limit: CommandTimeLimit,
    pub launcher: Launcher,
    pub folder_to_fill: Option<PathBuf>,
}

impl CommandsToRun {
    pub fn that_save_the_stack_in(self, folder: PathBuf) -> Self {
        Self {
            environment: self.environment.with_the_stack_state_in(&folder),
            folder_to_fill: Some(folder),
            ..self
        }
    }

    pub fn that_return_the_stack_from(self, folder: &Path) -> Self {
        Self {
            environment: self.environment.with_the_stack_state_in(folder),
            ..self
        }
    }
}
