use super::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BaseGate {
    Due { red_commands: Vec<FailedCommand> },
    Red { red_commands: Vec<FailedCommand> },
    Settled,
}

impl BaseGate {
    pub(super) const NOT_RUN_YET: Self = Self::Due {
        red_commands: Vec::new(),
    };

    pub(super) fn of(commands: &[String]) -> Self {
        if commands.is_empty() {
            Self::Settled
        } else {
            Self::NOT_RUN_YET
        }
    }
}
