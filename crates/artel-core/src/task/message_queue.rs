use artel_proto::{BodyReference, MessageDelivery};

use super::QueuedMessage;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct MessageQueue {
    messages: Vec<QueuedMessage>,
}

impl MessageQueue {
    pub(super) fn queue(
        &mut self,
        number: u64,
        delivery: MessageDelivery,
        text: Option<BodyReference>,
    ) {
        self.messages.push(QueuedMessage {
            number,
            delivery,
            text,
            sent_with_turn: None,
        });
    }

    pub(super) fn edit(&mut self, number: u64, text: Option<BodyReference>) {
        if let Some(message) = self.unsent_mut(number) {
            message.text = text;
        }
    }

    pub(super) fn remove_unsent(&mut self, number: u64) {
        self.messages
            .retain(|message| message.number != number || message.sent_with_turn.is_some());
    }

    pub(super) fn send_all_with(&mut self, turn: u64) {
        for message in &mut self.messages {
            message.sent_with_turn.get_or_insert(turn);
        }
    }

    pub(super) fn confirm_delivery(&mut self, number: u64) {
        self.messages
            .retain(|message| message.number != number || message.sent_with_turn.is_none());
    }

    pub(super) fn unsent(&self) -> impl Iterator<Item = &QueuedMessage> {
        self.messages
            .iter()
            .filter(|message| message.sent_with_turn.is_none())
    }

    pub(super) fn holds_unsent(&self, number: u64) -> bool {
        self.unsent().any(|message| message.number == number)
    }

    pub(super) fn holds_unsent_for_now(&self) -> bool {
        self.unsent()
            .any(|message| message.delivery == MessageDelivery::Now)
    }

    pub(super) fn first_sent(&self) -> Option<&QueuedMessage> {
        self.messages
            .iter()
            .find(|message| message.sent_with_turn.is_some())
    }

    fn unsent_mut(&mut self, number: u64) -> Option<&mut QueuedMessage> {
        self.messages
            .iter_mut()
            .find(|message| message.number == number && message.sent_with_turn.is_none())
    }
}
