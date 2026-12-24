use std::path::PathBuf;

use super::PermissionBoundary;
use super::harness_tools::HarnessToolsSetup;

#[derive(Debug, Clone)]
pub struct SessionSetup {
    pub directory: PathBuf,
    pub harness_tools: Option<HarnessToolsSetup>,
    pub previous_session: Option<String>,
    pub permission_mode: Option<String>,
    pub boundary: PermissionBoundary,
}
