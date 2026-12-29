use artel_agents::{LaunchOwner, ProcessOrigin};
use artel_proto::ResponseError;

use crate::place_of_the_refusal::PlaceOfTheRefusal;

#[derive(Clone)]
pub struct RefusedClient {
    whose_command_it_is: String,
    pub agent: Option<String>,
    pub place: PlaceOfTheRefusal,
}

impl RefusedClient {
    pub fn with_origin(origin: ProcessOrigin) -> Option<Self> {
        let (whose_command_it_is, agent, place) = match origin {
            ProcessOrigin::OutsideArtel => return None,
            ProcessOrigin::Launched(owner) => {
                let whose_command_it_is = format!("{owner} started this command");
                match owner {
                    LaunchOwner::AgentOfTheTask { task, agent } => (
                        whose_command_it_is,
                        Some(agent),
                        PlaceOfTheRefusal::Task(task),
                    ),
                    LaunchOwner::CommandOfTheTask { task } => {
                        (whose_command_it_is, None, PlaceOfTheRefusal::Task(task))
                    }
                    LaunchOwner::ReadinessCheckOfTheProject { project } => (
                        whose_command_it_is,
                        None,
                        PlaceOfTheRefusal::Project(project),
                    ),
                }
            }
            ProcessOrigin::NamedAfterAnAgent { agent } => (
                format!("agent `{agent}` started this command"),
                Some(agent),
                PlaceOfTheRefusal::EveryProject,
            ),
            ProcessOrigin::StartedByArteld => (
                "arteld started this command".to_owned(),
                None,
                PlaceOfTheRefusal::EveryProject,
            ),
            ProcessOrigin::OutlivedTheLeaderOfItsSession => (
                "the process that opened the session of this command has ended".to_owned(),
                None,
                PlaceOfTheRefusal::EveryProject,
            ),
            ProcessOrigin::Unidentified => (
                "arteld could not find out who started this command".to_owned(),
                None,
                PlaceOfTheRefusal::EveryProject,
            ),
        };
        Some(Self {
            whose_command_it_is,
            agent,
            place,
        })
    }

    pub fn refusal(&self) -> ResponseError {
        ResponseError::refused(format!(
            "{}: only the human operates artel",
            self.whose_command_it_is
        ))
    }
}
