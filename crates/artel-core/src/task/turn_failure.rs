use artel_proto::{BodyReference, ProviderFailure};
use jiff::Timestamp;

pub(super) struct TurnFailure<'event> {
    pub(super) text: Option<&'event BodyReference>,
    pub(super) of_the_provider: Option<ProviderFailure>,
    pub(super) next_agent: Option<&'event str>,
    pub(super) next_turn_at: Option<Timestamp>,
}
