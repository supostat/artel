use artel_proto::BodyReference;
use jiff::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standstill {
    Quiet,
    NoReadySignal,
    Blocked {
        reason: String,
    },
    StoppedByTheHuman,
    TurnTimedOut,
    TurnsKeepFailing {
        last_failure: Option<BodyReference>,
    },
    SignInRequired {
        agent: Option<String>,
        failure: Option<BodyReference>,
    },
    ProviderPause {
        until: Timestamp,
    },
    ProviderUnavailable,
    RetryAsked,
}
