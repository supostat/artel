use artel_proto::{BodyReference, MessageDelivery};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessage {
    pub(super) number: u64,
    pub(super) delivery: MessageDelivery,
    pub(super) text: Option<BodyReference>,
    pub(super) sent_with_turn: Option<u64>,
}

impl QueuedMessage {
    pub fn number(&self) -> u64 {
        self.number
    }

    pub fn delivery(&self) -> MessageDelivery {
        self.delivery
    }

    pub fn text(&self) -> Option<&BodyReference> {
        self.text.as_ref()
    }
}
