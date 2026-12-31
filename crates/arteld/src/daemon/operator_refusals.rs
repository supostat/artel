use artel_agents::SessionsBesideThisProcess;
use artel_proto::{EventKind, Occurrence, Operation, ResponseError};
use jiff::Timestamp;

use super::Daemon;
use crate::connected_client::ConnectedClient;
use crate::daemon_error::DaemonError;
use crate::place_of_the_refusal::PlaceOfTheRefusal;
use crate::processes_named_without_a_check::ProcessesNamedWithoutACheck;
use crate::refused_client::RefusedClient;

impl Daemon {
    pub(super) fn refuse_everyone_but_the_human(
        &mut self,
        connection: u64,
        operation: &Operation,
    ) -> Result<(), ResponseError> {
        let ConnectedClient {
            pid_to_find_in_the_unverified_journals,
            refused,
        } = &self.connection(connection)?.client;
        let named_in_a_journal = pid_to_find_in_the_unverified_journals
            .and_then(|pid| self.refused_beside_an_unverified_journal(pid));
        let Some(client) = named_in_a_journal.or_else(|| refused.clone()) else {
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

    fn refused_beside_an_unverified_journal(&self, pid: u32) -> Option<RefusedClient> {
        let named_in_the_journals: Vec<(&String, &ProcessesNamedWithoutACheck)> = self
            .journal_questions
            .iter()
            .filter_map(|(project, question)| {
                Some((project, question.processes_that_may_still_run()?))
            })
            .collect();
        if named_in_the_journals.is_empty() {
            return None;
        }
        let sessions = SessionsBesideThisProcess::seen_now();
        let Some((sessions, leaders)) = sessions.and_then(|sessions| {
            let leaders = sessions.leaders_nearest_first_to(pid)?;
            Some((sessions, leaders))
        }) else {
            return Some(RefusedClient::that_nobody_can_identify());
        };
        leaders.into_iter().find_map(|leader| {
            let (project, _) = named_in_the_journals
                .iter()
                .find(|(_, processes)| processes.have_a_survivor_with(leader, &sessions))?;
            Some(RefusedClient::led_by_a_process_named_without_a_check(
                leader, project,
            ))
        })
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
