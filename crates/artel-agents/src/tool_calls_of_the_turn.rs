use agent_client_protocol::v1::schema::{ToolCallId, ToolCallUpdateFields};
use artel_proto::EventKind;
use jiff::Timestamp;

use super::tool_call_progress::ToolCallProgress;

#[derive(Default)]
pub(crate) struct ToolCallsOfTheTurn {
    calls: Vec<ToolCallProgress>,
}

impl ToolCallsOfTheTurn {
    pub(crate) fn report_of_a_visible_change(
        &mut self,
        call: &ToolCallId,
        fields: &ToolCallUpdateFields,
        update: String,
    ) -> Option<(EventKind, String)> {
        let progress = self.progress_of(call);
        let shown_before = progress.event_kind();
        progress.take(fields, update);
        (progress.event_kind() != shown_before).then(|| progress.report())
    }

    pub(crate) fn reports_of_the_rest(&mut self) -> Vec<(Timestamp, EventKind, String)> {
        self.calls
            .iter_mut()
            .filter(|progress| progress.has_updates_to_report())
            .map(|progress| {
                let (kind, body) = progress.report();
                (progress.last_update_at(), kind, body)
            })
            .collect()
    }

    fn progress_of(&mut self, call: &ToolCallId) -> &mut ToolCallProgress {
        let position = match self
            .calls
            .iter()
            .position(|progress| &progress.call == call)
        {
            Some(position) => position,
            None => {
                self.calls.push(ToolCallProgress::of(call.clone()));
                self.calls.len() - 1
            }
        };
        &mut self.calls[position]
    }
}
