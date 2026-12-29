use std::fmt::{self, Display, Formatter};

use artel_proto::TaskAddress;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum LaunchOwner {
    AgentOfTheTask { task: TaskAddress, agent: String },
    CommandOfTheTask { task: TaskAddress },
    ReadinessCheckOfTheProject { project: String },
}

impl Display for LaunchOwner {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::AgentOfTheTask { task, agent } => {
                write!(formatter, "agent `{agent}` of task {task}")
            }
            Self::CommandOfTheTask { task } => {
                write!(formatter, "a command of the project in task {task}")
            }
            Self::ReadinessCheckOfTheProject { project } => {
                write!(formatter, "the readiness check of project `{project}`")
            }
        }
    }
}
