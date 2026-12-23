use artel_core::settings::AcpAgent;

use super::AgentRejection;

pub struct Engagement<Engaged> {
    pub agent: AcpAgent,
    pub engaged: Engaged,
    pub rejections: Vec<AgentRejection>,
}
