use artel_agents::{AgentRejection, EventDraft};
use artel_core::settings::AcpAgent;

pub struct SessionEngagement {
    pub rejections: Vec<AgentRejection>,
    pub engaged: Result<EngagedSession, String>,
}

pub enum EngagedSession {
    KeptFromTheEarlierStep {
        agent: AcpAgent,
    },
    Opened {
        agent: AcpAgent,
        session: String,
        opening_drafts: Vec<EventDraft>,
        continues_an_earlier_conversation: bool,
    },
}
