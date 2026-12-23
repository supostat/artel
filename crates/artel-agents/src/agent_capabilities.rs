use artel_proto::EventKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCapabilities {
    pub load_session: bool,
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub modes: Vec<String>,
}

impl AgentCapabilities {
    pub(crate) fn event_kind(&self) -> EventKind {
        EventKind::AgentCapabilities {
            load_session: self.load_session,
            mcp_http: self.mcp_http,
            mcp_sse: self.mcp_sse,
            modes: self.modes.clone(),
        }
    }
}
