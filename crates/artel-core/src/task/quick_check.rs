use super::FailedCommand;
use super::turn_signal::TurnSignal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct QuickCheck {
    pub(super) turn: u64,
    pub(super) signal_of_the_turn: Option<TurnSignal>,
    pub(super) agent_can_signal: bool,
    pub(super) red_commands: Vec<FailedCommand>,
}
