#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TurnSignal {
    Ready,
    Blocked { reason: String },
}
