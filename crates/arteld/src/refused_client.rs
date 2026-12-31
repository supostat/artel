use artel_agents::{LaunchOwner, ProcessOrigin};
use artel_proto::ResponseError;

use crate::place_of_the_refusal::PlaceOfTheRefusal;

#[derive(Clone)]
pub struct RefusedClient {
    refusal: String,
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
            ProcessOrigin::RunsWithLoweredPriority => {
                return Some(Self::that_runs_with_lowered_priority());
            }
            ProcessOrigin::Unidentified => return Some(Self::that_nobody_can_identify()),
        };
        Some(Self {
            refusal: refusal_because(&whose_command_it_is),
            agent,
            place,
        })
    }

    pub fn that_nobody_can_identify() -> Self {
        Self {
            refusal: refusal_because("arteld could not find out who started this command"),
            agent: None,
            place: PlaceOfTheRefusal::EveryProject,
        }
    }

    fn that_runs_with_lowered_priority() -> Self {
        let refusal = refusal_because(
            "this command runs with the lowered priority that arteld gives to everything it starts",
        );
        Self {
            refusal: format!("{refusal}. If this is your terminal, open another one"),
            agent: None,
            place: PlaceOfTheRefusal::EveryProject,
        }
    }

    pub fn led_by_a_process_named_without_a_check(leader: u32, project: &str) -> Self {
        let refusal = refusal_because(&format!(
            "process {leader}, named in the unverified journal of project `{project}`, \
             started this command"
        ));
        Self {
            refusal: format!(
                "{refusal}. If this process is your terminal, its line is forged: \
                 answer from another one"
            ),
            agent: None,
            place: PlaceOfTheRefusal::Project(project.to_owned()),
        }
    }

    pub fn refusal(&self) -> ResponseError {
        ResponseError::refused(self.refusal.clone())
    }
}

fn refusal_because(whose_command_it_is: &str) -> String {
    format!("{whose_command_it_is}: only the human operates artel")
}
