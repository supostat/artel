use artel_agents::ProcessOrigin;

use crate::refused_client::RefusedClient;

pub enum ConnectedClient {
    OutsideArtel { pid: u32 },
    Refused(RefusedClient),
}

impl ConnectedClient {
    pub fn with_origin(pid: u32, origin: ProcessOrigin) -> Self {
        RefusedClient::with_origin(origin).map_or(Self::OutsideArtel { pid }, Self::Refused)
    }

    pub fn that_nobody_can_identify() -> Self {
        Self::Refused(RefusedClient::that_nobody_can_identify())
    }
}
