use std::collections::BTreeSet;
use std::mem;

use artel_agents::LaunchOwner;
use artel_core::task::{StartOfWork, TaskState};
use artel_proto::{Event, EventKind, TaskAddress};
use jiff::Timestamp;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::open_journal_question::OpenJournalQuestion;
use crate::readiness_history::ReadinessHistory;
use crate::recorded_files_question::RecordedFilesQuestion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSignOfTheDaemon {
    Started,
    Stopped,
}

#[derive(Default)]
pub struct TracesOfTheEarlierDaemon {
    pub last_sign: Option<(Timestamp, LastSignOfTheDaemon)>,
    pub accepted: Option<(Timestamp, AcceptedOnRecord)>,
    pub accepted_in_unverified_lines: Option<(Timestamp, AcceptedOnRecord)>,
    pub files_question: Option<(Timestamp, Option<RecordedFilesQuestion>)>,
    pub launched: BTreeSet<String>,
    pub may_hide_somebody: bool,
    journal_is_in_question: bool,
    survivors_may_have_outlived_the_answer: bool,
}

impl TracesOfTheEarlierDaemon {
    pub fn left_in(events: &[Event]) -> Self {
        let mut traces = Self::default();
        for event in events {
            traces.apply(event);
        }
        traces.launched.extend(work_left_unfinished_in(events));
        traces.survivors_may_have_outlived_the_answer =
            OpenJournalQuestion::of(events).survivors_may_have_outlived_the_answer();
        traces
    }

    pub fn show_work_beside_an_unverified_journal(&self) -> bool {
        (self.journal_is_in_question || self.survivors_may_have_outlived_the_answer)
            && (self.last_sign.is_some() || self.accepted.is_some())
    }

    fn apply(&mut self, event: &Event) {
        let time = event.occurrence.time;
        match &event.occurrence.kind {
            EventKind::UnverifiedJournalFound { .. } => self.prove_nothing_by_the_lines_above(),
            EventKind::UnverifiedJournalAccepted { .. } => self.journal_is_in_question = false,
            EventKind::DaemonStarted { .. } => {
                self.last_sign = Some((time, LastSignOfTheDaemon::Started));
                self.launched.clear();
            }
            EventKind::DaemonStopped => {
                self.last_sign = Some((time, LastSignOfTheDaemon::Stopped));
            }
            EventKind::SettingsChanged {
                shared_config_sha256,
                accepted_files_sha256,
            } => {
                if let Some(accepted) = self.accepted_after_the_change(
                    event,
                    shared_config_sha256.as_ref(),
                    accepted_files_sha256.as_ref(),
                ) {
                    self.accepted = Some((time, accepted));
                    self.may_hide_somebody = false;
                }
            }
            EventKind::UnacceptedFilesFound { at_work, .. } => {
                if let Some(accepted_revision) = event.occurrence.config_revision.clone() {
                    let question = RecordedFilesQuestion {
                        at_work: at_work.iter().cloned().collect(),
                        accepted_revision,
                    };
                    self.files_question = Some((time, Some(question)));
                }
            }
            EventKind::UnacceptedFilesDecided { .. } => self.files_question = Some((time, None)),
            _ => self.launched.extend(owner_of_a_process_told_by(event)),
        }
    }

    fn prove_nothing_by_the_lines_above(&mut self) {
        let unverified = mem::take(self);
        let at_work_at_the_question = unverified
            .files_question
            .and_then(|(_, question)| question)
            .map(|question| question.at_work)
            .unwrap_or_default();
        *self = Self {
            accepted_in_unverified_lines: unverified
                .accepted
                .or(unverified.accepted_in_unverified_lines),
            launched: &unverified.launched | &at_work_at_the_question,
            may_hide_somebody: true,
            journal_is_in_question: true,
            ..Self::default()
        };
    }

    fn accepted_after_the_change(
        &self,
        event: &Event,
        shared_config_sha256: Option<&String>,
        accepted_files_sha256: Option<&String>,
    ) -> Option<AcceptedOnRecord> {
        let earlier_shared_config_sha256 = self
            .accepted
            .as_ref()
            .and_then(|(_, accepted)| accepted.shared_config_sha256.as_ref());
        Some(AcceptedOnRecord {
            revision: event.occurrence.config_revision.clone()?,
            files_sha256: accepted_files_sha256?.clone(),
            shared_config_sha256: shared_config_sha256
                .or(earlier_shared_config_sha256)
                .cloned(),
        })
    }
}

fn owner_of_a_process_told_by(event: &Event) -> Option<String> {
    let task = event.occurrence.task.map(|task| TaskAddress {
        project: event.project.clone(),
        task,
    });
    let owner = match (&event.occurrence.kind, task) {
        (EventKind::AgentStarted { .. }, Some(task)) => match event.occurrence.agent.clone() {
            Some(agent) => LaunchOwner::AgentOfTheTask { task, agent },
            None => LaunchOwner::CommandOfTheTask { task },
        },
        (
            EventKind::GateStarted { .. }
            | EventKind::CheckCommandStarted { .. }
            | EventKind::BranchSyncStarted { .. }
            | EventKind::CopyScriptFinished { .. },
            Some(task),
        ) => LaunchOwner::CommandOfTheTask { task },
        (
            EventKind::CheckCommandStarted { .. }
            | EventKind::ReadinessStarted
            | EventKind::ReadinessStageStarted { .. },
            None,
        ) => readiness_check_in_the_project_of(event),
        _ => return None,
    };
    Some(owner.to_string())
}

fn readiness_check_in_the_project_of(event: &Event) -> LaunchOwner {
    LaunchOwner::ReadinessCheckOfTheProject {
        project: event.project.clone(),
    }
}

fn work_left_unfinished_in(events: &[Event]) -> Vec<String> {
    let unfinished_tasks = events.iter().filter_map(|created| {
        let (EventKind::TaskCreated { .. }, Some(task)) =
            (&created.occurrence.kind, created.occurrence.task)
        else {
            return None;
        };
        let state = TaskState::fold(task, events)?;
        let awaited_effect = state.pending_effects().into_iter().next()?;
        let address = TaskAddress {
            project: created.project.clone(),
            task,
        };
        (!state.holds_back(&awaited_effect, StartOfWork::Allowed))
            .then(|| format!("the unfinished work of task {address}"))
    });
    let unfinished_readiness_check = ReadinessHistory::of(events)
        .unfinished_check()
        .and(events.last())
        .map(|last| readiness_check_in_the_project_of(last).to_string());
    unfinished_tasks.chain(unfinished_readiness_check).collect()
}
