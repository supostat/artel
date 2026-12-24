use std::collections::BTreeMap;

use artel_proto::{Event, EventKind, KnownCapabilities};

#[derive(Default)]
pub struct CapabilitiesOfAgents {
    last_declared: BTreeMap<String, KnownCapabilities>,
}

impl CapabilitiesOfAgents {
    pub fn learn_from(&mut self, event: &Event) {
        let EventKind::AgentCapabilities {
            load_session,
            mcp_http,
            mcp_sse,
            modes,
        } = &event.occurrence.kind
        else {
            return;
        };
        let Some(agent) = &event.occurrence.agent else {
            return;
        };
        let declared_at = event.occurrence.time;
        let is_older_than_the_known = self
            .last_declared
            .get(agent)
            .is_some_and(|known| known.declared_at > declared_at);
        if is_older_than_the_known {
            return;
        }
        self.last_declared.insert(
            agent.clone(),
            KnownCapabilities {
                declared_at,
                load_session: *load_session,
                mcp_http: *mcp_http,
                mcp_sse: *mcp_sse,
                modes: modes.clone(),
            },
        );
    }

    pub fn of_agent(&self, agent: &str) -> Option<&KnownCapabilities> {
        self.last_declared.get(agent)
    }
}
