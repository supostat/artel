use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownCapabilities {
    pub declared_at: Timestamp,
    pub load_session: bool,
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub modes: Vec<String>,
}
