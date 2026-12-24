use super::PendingToolCall;

#[derive(Debug)]
pub enum ToolSocketNews {
    BridgeConnected,
    Called(PendingToolCall),
}
