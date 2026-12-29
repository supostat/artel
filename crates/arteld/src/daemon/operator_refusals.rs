use artel_proto::{EventKind, Occurrence, Operation, ResponseError};
use jiff::Timestamp;

use super::Daemon;
use crate::daemon_error::DaemonError;
use crate::place_of_the_refusal::PlaceOfTheRefusal;
use crate::refused_client::RefusedClient;

impl Daemon {
    pub(super) fn refuse_everyone_but_the_human(
        &mut self,
        connection: u64,
        operation: &Operation,
    ) -> Result<(), ResponseError> {
        let Some(client) = self.connection(connection)?.refused_client.clone() else {
            return Ok(());
        };
        let method = operation.method();
        for project in self.projects_that_record_the_refusal(&client.place) {
            if let Err(error) = self.record_the_refusal(&project, &client, method) {
                eprintln!(
                    "arteld: the refusal of `{method}` is not in the journal of project `{project}`: {error}"
                );
            }
        }
        Err(client.refusal())
    }

    fn projects_that_record_the_refusal(&self, place: &PlaceOfTheRefusal) -> Vec<String> {
        match place {
            PlaceOfTheRefusal::Task(task) => vec![task.project.clone()],
            PlaceOfTheRefusal::Project(project) => vec![project.clone()],
            PlaceOfTheRefusal::EveryProject => self
                .journals_of_registered_projects()
                .map(|(project, _)| project.clone())
                .collect(),
        }
    }

    fn record_the_refusal(
        &mut self,
        project: &str,
        client: &RefusedClient,
        method: &str,
    ) -> Result<(), DaemonError> {
        let refused = EventKind::OperatorChannelRefused {
            operation: method.to_owned(),
        };
        let refusal = match &client.place {
            PlaceOfTheRefusal::Task(task) => self.occurrence_of_task(task, refused)?,
            PlaceOfTheRefusal::Project(_) | PlaceOfTheRefusal::EveryProject => {
                Occurrence::new(Timestamp::now(), refused)
            }
        };
        let refusal = Occurrence {
            agent: client.agent.clone(),
            ..refusal
        };
        self.record(project, refusal, None)?;
        Ok(())
    }
}
