use std::collections::BTreeMap;

use artel_core::daemon_record::{KeeperNote, LostKeeperNotes};
use artel_proto::{Event, EventKind, Occurrence};
use jiff::Timestamp;

use super::Daemon;
use crate::daemon_error::DaemonError;
use crate::open_processes_question::OpenProcessesQuestion;

impl Daemon {
    pub(super) fn take_in_the_lost_keeper(&mut self, note: KeeperNote) -> Result<(), DaemonError> {
        self.ask_about_the_processes_left_without(note.clone());
        self.record_the_lost_keeper(&note)
    }

    pub(super) fn ask_about_the_lost_keepers(
        &mut self,
        notes: LostKeeperNotes,
        events_of_the_earlier_daemon: &BTreeMap<String, Vec<Event>>,
    ) -> Result<(), DaemonError> {
        for note in notes.readable() {
            let is_told_already = events_of_the_earlier_daemon
                .values()
                .flatten()
                .any(|event| tells_of_the_loss_of(event, note));
            if !is_told_already {
                self.record_the_lost_keeper(note)?;
            }
        }
        if !notes.is_empty() {
            self.processes_question = Some(OpenProcessesQuestion::about(notes));
        }
        Ok(())
    }

    fn record_the_lost_keeper(&mut self, note: &KeeperNote) -> Result<(), DaemonError> {
        for project in self.projects_that_record_the_loss_of(note) {
            let lost = self.occurrence_of_the_loss_of(note)?;
            self.record(&project, lost, None)?;
        }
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

fn tells_of_the_loss_of(event: &Event, note: &KeeperNote) -> bool {
    matches!(
        event.occurrence.kind,
        EventKind::AgentKeeperLost { pid, started_at, .. }
            if pid == note.pid && started_at == note.started_at
    )
}
