use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standstill {
    Quiet,
    NoReadySignal,
    Blocked { reason: String },
    StoppedByTheHuman,
    TurnTimedOut,
    TurnsKeepFailing { last_failure: Option<BodyReference> },
    RetryAsked,
}
