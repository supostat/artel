use artel_proto::BodyReference;

use super::FailedCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StackCommandsFailure {
    Command(FailedCommand),
    StoppedByTheHuman,
    NotInTheSettings,
}

impl StackCommandsFailure {
    pub(super) fn of_the_list(
        passed: bool,
        failed_command: Option<&FailedCommand>,
    ) -> Option<Self> {
        match failed_command {
            Some(failed_command) => Some(Self::Command(failed_command.clone())),
            None if passed => None,
            None => Some(Self::NotInTheSettings),
        }
    }

    pub(crate) fn cause(&self) -> String {
        match self {
            Self::Command(failed_command) => failed_command.failure(),
            Self::StoppedByTheHuman => "the human stopped the commands".to_owned(),
            Self::NotInTheSettings => {
                "the settings of the project no longer name the commands".to_owned()
            }
        }
    }

    pub(super) fn output(&self) -> Option<BodyReference> {
        match self {
            Self::Command(failed_command) => failed_command.output.clone(),
            Self::StoppedByTheHuman | Self::NotInTheSettings => None,
        }
    }
}
