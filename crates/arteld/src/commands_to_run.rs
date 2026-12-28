use std::path::PathBuf;

use artel_agents::Launcher;
use artel_core::environment::ListedEnvironment;

use crate::command_time_limit::CommandTimeLimit;

pub struct CommandsToRun {
    pub commands: Vec<String>,
    pub directory: PathBuf,
    pub environment: ListedEnvironment,
    pub time_limit: CommandTimeLimit,
    pub launcher: Launcher,
}
