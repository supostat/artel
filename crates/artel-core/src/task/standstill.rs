#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Standstill {
    Quiet,
    NoReadySignal,
    Blocked { reason: String },
}
