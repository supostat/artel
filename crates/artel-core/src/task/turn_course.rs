use super::TurnPrompt;
use super::turn_signal::TurnSignal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TurnCourse {
    pub(super) prompt: TurnPrompt,
    pub(super) signal: Option<TurnSignal>,
    pub(super) stop_requested: bool,
    pub(super) timed_out: bool,
}

impl TurnCourse {
    pub(super) fn begun_with(prompt: TurnPrompt) -> Self {
        Self {
            prompt,
            signal: None,
            stop_requested: false,
            timed_out: false,
        }
    }
}
