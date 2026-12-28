use artel_core::task::FailedCommand;
use artel_proto::{ConditionState, ShownCondition};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionRecord {
    Running {
        failed_command: Option<FailedCommand>,
    },
    Met,
    NotMet {
        command: String,
    },
    Unknown {
        broken_command: Option<String>,
    },
}

impl ConditionRecord {
    pub fn finished_after(failed_command: Option<FailedCommand>) -> Self {
        match failed_command {
            None => Self::Met,
            Some(failed_command) if failed_command.leaves_the_condition_unmet() => Self::NotMet {
                command: failed_command.command,
            },
            Some(broken_command) => Self::Unknown {
                broken_command: Some(broken_command.command),
            },
        }
    }

    pub fn shown(&self, commands_of_the_step: &[String]) -> ShownCondition {
        let (state, deciding_command) = match self {
            Self::Running { .. } => (ConditionState::Running, None),
            Self::Met => (ConditionState::Met, None),
            Self::NotMet { command } => (ConditionState::NotMet, Some(command)),
            Self::Unknown { broken_command } => (ConditionState::Unknown, broken_command.as_ref()),
        };
        ShownCondition {
            commands: match deciding_command {
                Some(command) => vec![command.clone()],
                None => commands_of_the_step.to_vec(),
            },
            state,
        }
    }
}
