use artel_agents::LaunchOwner;
use artel_proto::{Event, EventKind, TaskAddress};

pub fn launch_owner_told_by(event: &Event) -> Option<LaunchOwner> {
    let task = event.occurrence.task.map(|task| TaskAddress {
        project: event.project.clone(),
        task,
    });
    match (&event.occurrence.kind, task) {
        (EventKind::AgentStarted { .. }, Some(task)) => {
            Some(match event.occurrence.agent.clone() {
                Some(agent) => LaunchOwner::AgentOfTheTask { task, agent },
                None => LaunchOwner::CommandOfTheTask { task },
            })
        }
        (
            EventKind::GateStarted { .. }
            | EventKind::CheckCommandStarted { .. }
            | EventKind::BranchSyncStarted { .. }
            | EventKind::CopyScriptFinished { .. },
            Some(task),
        ) => Some(LaunchOwner::CommandOfTheTask { task }),
        (
            EventKind::CheckCommandStarted { .. }
            | EventKind::ReadinessStarted
            | EventKind::ReadinessStageStarted { .. },
            None,
        ) => Some(readiness_check_in_the_project_of(event)),
        _ => None,
    }
}

pub fn readiness_check_in_the_project_of(event: &Event) -> LaunchOwner {
    LaunchOwner::ReadinessCheckOfTheProject {
        project: event.project.clone(),
    }
}
