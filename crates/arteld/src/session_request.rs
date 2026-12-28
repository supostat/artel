use std::path::PathBuf;

use artel_agents::harness_tools::HarnessToolsSetup;
use artel_agents::{Casting, KeeperCommand, LaunchedProcesses, SessionLimits};
use artel_core::settings::Roles;

use crate::earlier_session::EarlierSession;

pub struct SessionRequest {
    pub roles: Roles,
    pub role: String,
    pub casting: Casting,
    pub variables_named_by_the_project: Vec<String>,
    pub copy_directory: PathBuf,
    pub share_targets: Vec<PathBuf>,
    pub harness_tools: HarnessToolsSetup,
    pub keeper: KeeperCommand,
    pub agent_of_the_live_session: Option<String>,
    pub last_session_of_the_task: Option<EarlierSession>,
    pub limits: SessionLimits,
    pub launched_processes: LaunchedProcesses,
}
