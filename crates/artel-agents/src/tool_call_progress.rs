use agent_client_protocol::v1::schema::{ToolCallId, ToolCallUpdateFields};
use artel_proto::EventKind;
use jiff::Timestamp;

use super::wire_form::wire_name;

pub(crate) struct ToolCallProgress {
    pub(crate) call: ToolCallId,
    title: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    updates_not_reported_yet: Vec<String>,
    last_update_at: Timestamp,
}

impl ToolCallProgress {
    pub(crate) fn of(call: ToolCallId) -> Self {
        Self {
            call,
            title: None,
            kind: None,
            status: None,
            updates_not_reported_yet: Vec::new(),
            last_update_at: Timestamp::now(),
        }
    }

    pub(crate) fn event_kind(&self) -> EventKind {
        EventKind::ToolCall {
            call: self.call.0.to_string(),
            title: self.title.clone(),
            kind: self.kind.clone(),
            status: self.status.clone(),
        }
    }

    pub(crate) fn take(&mut self, fields: &ToolCallUpdateFields, update: String) {
        if let Some(title) = &fields.title {
            self.title = Some(title.clone());
        }
        if let Some(kind) = &fields.kind {
            self.kind = Some(wire_name(kind));
        }
        if let Some(status) = &fields.status {
            self.status = Some(wire_name(status));
        }
        self.updates_not_reported_yet.push(update);
        self.last_update_at = Timestamp::now();
    }

    pub(crate) fn last_update_at(&self) -> Timestamp {
        self.last_update_at
    }

    pub(crate) fn has_updates_to_report(&self) -> bool {
        !self.updates_not_reported_yet.is_empty()
    }

    pub(crate) fn report(&mut self) -> (EventKind, String) {
        let updates = std::mem::take(&mut self.updates_not_reported_yet);
        (self.event_kind(), updates.join("\n"))
    }
}
