use artel_core::daemon_record::KeeperNote;
use artel_proto::{EventKind, Occurrence};
use jiff::Timestamp;

use super::Daemon;
use crate::daemon_error::DaemonError;

impl Daemon {
    pub(super) fn record_the_lost_keeper(&mut self, note: &KeeperNote) -> Result<(), DaemonError> {
        let projects = self.projects_that_record_the_loss_of(note);
        if projects.is_empty() {
            return Ok(());
        }
        for project in projects {
            let lost = self.occurrence_of_the_loss_of(note)?;
            self.record(&project, lost, None)?;
        }
        self.daemon_record.keeper_notes().remove(note)?;
        Ok(())
    }

    fn projects_that_record_the_loss_of(&self, note: &KeeperNote) -> Vec<String> {
        let project_of_the_task = &note.task.project;
        if self.journal(project_of_the_task).is_ok() {
            return vec![project_of_the_task.clone()];
        }
        self.journals.keys().cloned().collect()
    }

    fn occurrence_of_the_loss_of(&self, note: &KeeperNote) -> Result<Occurrence, DaemonError> {
        let lost = EventKind::AgentKeeperLost {
            pid: note.pid,
            started_at: note.started_at,
            kept_task: note.task.clone(),
        };
        let occurrence = if self.tasks.contains_key(&note.task) {
            self.occurrence_of_task(&note.task, lost)?
        } else {
            Occurrence::new(Timestamp::now(), lost)
        };
        Ok(Occurrence {
            agent: Some(note.agent.clone()),
            ..occurrence
        })
    }
}
