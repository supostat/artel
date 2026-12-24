use artel_proto::BodyReference;
use jiff::{SignedDuration, Timestamp};

const PAUSES: [SignedDuration; 4] = [
    SignedDuration::from_secs(30),
    SignedDuration::from_secs(60),
    SignedDuration::from_secs(120),
    SignedDuration::from_secs(300),
];
const LONGEST_OUTAGE_WITHOUT_THE_HUMAN: SignedDuration = SignedDuration::from_secs(300);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProviderOutage {
    pub(super) began_at: Timestamp,
    pub(super) failed_agent: Option<String>,
    pub(super) last_failure: Option<BodyReference>,
    pub(super) refused_agents: Vec<String>,
    pub(super) needs_the_human: bool,
    pauses_made: usize,
}

impl ProviderOutage {
    pub(super) fn begun_at(began_at: Timestamp) -> Self {
        Self {
            began_at,
            failed_agent: None,
            last_failure: None,
            refused_agents: Vec::new(),
            needs_the_human: false,
            pauses_made: 0,
        }
    }

    pub(super) fn first_pause() -> SignedDuration {
        PAUSES[0]
    }

    pub(super) fn next_pause(&self) -> SignedDuration {
        PAUSES[self.pauses_made.min(PAUSES.len() - 1)]
    }

    pub(super) fn last_until(&mut self, moment: Timestamp) {
        if moment.duration_since(self.began_at) >= LONGEST_OUTAGE_WITHOUT_THE_HUMAN {
            self.needs_the_human = true;
        }
    }

    pub(super) fn begin_a_pause(&mut self) {
        self.pauses_made += 1;
        self.refused_agents.clear();
    }

    pub(super) fn wait_for_the_human(&mut self) {
        self.needs_the_human = true;
        self.refused_agents.clear();
    }
}
