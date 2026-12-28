use artel_proto::TaskAddress;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchOwner {
    AgentOfTheTask { task: TaskAddress, agent: String },
    CommandOfTheTask { task: TaskAddress },
    ReadinessCheckOfTheProject { project: String },
}
