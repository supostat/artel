use std::collections::BTreeMap;

use crate::{ClientError, DaemonFrame, Event, OperatorClient, Subscription};

pub struct EventFeed {
    client: OperatorClient,
    journal_ends_at_subscription: BTreeMap<String, u64>,
}

impl EventFeed {
    pub(crate) fn new(client: OperatorClient, subscription: Subscription) -> Self {
        Self {
            client,
            journal_ends_at_subscription: subscription.journal_ends,
        }
    }

    pub fn journal_ends_at_subscription(&self) -> &BTreeMap<String, u64> {
        &self.journal_ends_at_subscription
    }

    pub async fn next_event(&mut self) -> Result<Event, ClientError> {
        match self.client.next_frame().await? {
            (DaemonFrame::Event(event), _) => Ok(*event),
            (DaemonFrame::Response(_), line) => Err(ClientError::UnexpectedFrame { line }),
        }
    }
}
