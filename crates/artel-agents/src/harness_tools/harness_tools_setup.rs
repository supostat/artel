use std::path::PathBuf;

use crate::ToolServer;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessToolsSetup {
    pub socket: PathBuf,
    pub bridge: ToolServer,
}
