use std::path::PathBuf;

use super::harness_tools::HarnessToolsSetup;
use super::{PermissionBoundary, SessionLimits};

#[derive(Debug, Clone)]
pub struct SessionSetup {
    pub directory: PathBuf,
    pub harness_tools: Option<HarnessToolsSetup>,
    pub previous_session: Option<String>,
    pub permission_mode: Option<String>,
    pub boundary: PermissionBoundary,
    pub limits: SessionLimits,
}
