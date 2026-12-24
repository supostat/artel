use artel_core::attention::PermissionRequest;
use artel_proto::ProviderFailure;
use serde_json::Value;

use super::EventDraft;
use super::harness_tools::HarnessToolCall;

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Draft(Box<EventDraft>),
    ToolsConnected,
    ToolCalled {
        turn: u64,
        call: HarnessToolCall,
    },
    PermissionRequested {
        turn: u64,
        request: PermissionRequest,
    },
    TurnTimedOut {
        turn: u64,
    },
    TurnEnded {
        turn: u64,
        stop_reason: String,
        usage: Option<Value>,
    },
    TurnFailed {
        turn: u64,
        failure: String,
        provider_failure: Option<ProviderFailure>,
    },
    Closed {
        reason: String,
    },
}
