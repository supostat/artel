use artel_agents::ProcessOrigin;

use crate::refused_client::RefusedClient;

pub struct ConnectedClient {
    pub pid_to_find_in_the_unverified_journals: Option<u32>,
    pub refused: Option<RefusedClient>,
}

impl ConnectedClient {
    pub fn with_origin(pid: u32, origin: ProcessOrigin) -> Self {
        let nobody_names_it = matches!(
            origin,
            ProcessOrigin::OutsideArtel | ProcessOrigin::RunsWithLoweredPriority
        );
        Self {
            pid_to_find_in_the_unverified_journals: nobody_names_it.then_some(pid),
            refused: RefusedClient::with_origin(origin),
        }
    }

    pub fn that_nobody_can_identify() -> Self {
        Self {
            pid_to_find_in_the_unverified_journals: None,
            refused: Some(RefusedClient::that_nobody_can_identify()),
        }
    }
}
