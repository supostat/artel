use tokio::sync::oneshot;

use super::{ToolAnswer, ToolRequest};

#[derive(Debug)]
pub struct PendingToolCall {
    pub request: ToolRequest,
    pub(super) answer_to_the_bridge: oneshot::Sender<ToolAnswer>,
}

impl PendingToolCall {
    pub fn answer(self, answer: ToolAnswer) {
        let _a_bridge_that_left_needs_no_answer = self.answer_to_the_bridge.send(answer);
    }
}
