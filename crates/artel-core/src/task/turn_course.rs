use super::turn_signal::TurnSignal;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct TurnCourse {
    pub(super) signal: Option<TurnSignal>,
    pub(super) stop_requested: bool,
    pub(super) timed_out: bool,
}
