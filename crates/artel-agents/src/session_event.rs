use artel_core::attention::PermissionRequest;
use serde_json::Value;

use super::EventDraft;

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Draft(Box<EventDraft>),
    PermissionRequested {
        turn: u64,
        request: PermissionRequest,
    },
    TurnEnded {
        turn: u64,
        stop_reason: String,
        usage: Option<Value>,
    },
    TurnFailed {
        turn: u64,
        failure: String,
    },
    Closed {
        reason: String,
    },
}
