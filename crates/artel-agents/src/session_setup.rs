use std::path::PathBuf;

use super::{PermissionBoundary, ToolServer};

#[derive(Debug, Clone)]
pub struct SessionSetup {
    pub directory: PathBuf,
    pub tool_servers: Vec<ToolServer>,
    pub previous_session: Option<String>,
    pub boundary: PermissionBoundary,
}
