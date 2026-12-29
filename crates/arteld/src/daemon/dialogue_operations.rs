use std::collections::BTreeMap;

use artel_core::gate_statistics::{AgentInRole, GateStatistics, GateTally};
use artel_core::task::TaskCommand;
use artel_proto::{
    EventKind, ListedCopy, ListedGateTally, ListedMessage, QueueEdit, QueueRemove, ResponseError,
    SessionSend, SessionSetMode, StatsGates, TaskAddress, WorktreeList, WorktreeRemove,
};
use artel_worktree::{CopyError, TaskCopy, UncommittedChanges};

use super::{Answer, Daemon};
use crate::daemon_error::DaemonError;

impl Daemon {
    pub(super) fn send_message(
        &mut self,
        session_send: SessionSend,
    ) -> Result<Answer, ResponseError> {
        let SessionSend {
            project,
            task,
            text,
            delivery,
        } = session_send;
        let task = TaskAddress { project, task };
        refuse_empty_message(&text)?;
        let events = self.handle(
            &task,
            TaskCommand::QueueMessage { delivery },
            Some(text.as_bytes()),
        )?;
        self.let_the_task_move_again(&task);
        let Some(message_queued) = events.first() else {
            return Err(ResponseError::internal_error(
                "the queueing of a message gave no event",
            ));
        };
        Answer::of(ListedMessage {
            number: message_queued.sequence_number,
            delivery,
            text,
        })
    }

    pub(super) fn switch_mode(
        &mut self,
        session_set_mode: &SessionSetMode,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project: session_set_mode.project.clone(),
            task: session_set_mode.task,
        };
        self.command_of_the_human(
            &task,
            TaskCommand::SwitchMode {
                mode: session_set_mode.mode,
            },
        )
    }

    pub(super) fn list_queue(&self, task: &TaskAddress) -> Result<Answer, ResponseError> {
        Answer::of(self.queued_messages_of(task)?)
    }

    pub(super) fn edit_message(&mut self, queue_edit: QueueEdit) -> Result<Answer, ResponseError> {
        let QueueEdit {
            project,
            task,
            message,
            text,
        } = queue_edit;
        let task = TaskAddress { project, task };
        refuse_empty_message(&text)?;
        self.handle(
            &task,
            TaskCommand::EditMessage { message },
            Some(text.as_bytes()),
        )?;
        self.let_the_task_move_again(&task);
        Answer::of(self.queued_messages_of(&task)?)
    }

    pub(super) fn remove_message(
        &mut self,
        queue_remove: &QueueRemove,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project: queue_remove.project.clone(),
            task: queue_remove.task,
        };
        self.handle(
            &task,
            TaskCommand::RemoveMessage {
                message: queue_remove.message,
            },
            None,
        )?;
        self.let_the_task_move_again(&task);
        Answer::of(self.queued_messages_of(&task)?)
    }

    pub(super) fn gate_statistics(
        &self,
        stats_gates: &StatsGates,
    ) -> Result<Answer, ResponseError> {
        if let Some(project) = &stats_gates.only_project {
            self.journal(project)?;
        }
        let mut tallies: BTreeMap<AgentInRole, GateTally> = BTreeMap::new();
        for (project, journal) in self.journals_of_registered_projects() {
            let is_left_out = stats_gates
                .only_project
                .as_ref()
                .is_some_and(|only_project| only_project != project);
            if is_left_out {
                continue;
            }
            let events = journal.read_after(0).map_err(DaemonError::from)?;
            for (agent_in_role, tally) in GateStatistics::fold(&events).tallies() {
                *tallies.entry(agent_in_role.clone()).or_default() += *tally;
            }
        }
        Answer::of(
            tallies
                .into_iter()
                .map(|(agent_in_role, tally)| ListedGateTally {
                    agent: agent_in_role.agent,
                    role: agent_in_role.role,
                    visits: tally.visits,
                    passed_first_attempt: tally.passed_first_attempt,
                    attempts: tally.attempts,
                    turns: tally.turns,
                    ceiling_stops: tally.ceiling_stops,
                })
                .collect::<Vec<_>>(),
        )
    }

    pub(super) fn list_copies(
        &self,
        worktree_list: &WorktreeList,
    ) -> Result<Answer, ResponseError> {
        let project = &worktree_list.project;
        self.journal(project)?;
        let copies = self.copies_of(project)?.list().map_err(DaemonError::from)?;
        let dated_copies = self.dated_copies_of(project)?;
        let mut listed_copies = Vec::new();
        for copy in &copies {
            let task = TaskAddress {
                project: project.clone(),
                task: copy.task(),
            };
            if self.copy_is_being_removed(&task) {
                continue;
            }
            let listed_copy = self.listed_copy(project, copy)?;
            listed_copies.push(
                match dated_copies
                    .iter()
                    .find(|dated_copy| dated_copy.task == task)
                {
                    Some(dated_copy) => ListedCopy {
                        removal_date: Some(dated_copy.removal_date),
                        kept_because: self.reason_to_keep(copy, dated_copy)?,
                        ..listed_copy
                    },
                    None => listed_copy,
                },
            );
        }
        Answer::of(listed_copies)
    }

    pub(super) fn remove_copy(
        &mut self,
        worktree_remove: &WorktreeRemove,
    ) -> Result<Answer, ResponseError> {
        let task = TaskAddress {
            project: worktree_remove.project.clone(),
            task: worktree_remove.task,
        };
        let run = self.run(&task)?;
        if run.state.outcome().is_none() {
            return Err(DaemonError::CopyOfOpenTask { task }.into());
        }
        self.refuse_a_copy_that_is_being_removed(&task)?;
        self.refuse_a_task_with_unfinished_work_of_an_unverified_line(&task)?;
        if run.teardown_is_not_over() {
            return Err(DaemonError::TaskIsBusy { task }.into());
        }
        let copies = self.copies_of(&task.project)?;
        let Some(copy) = copies.of_task(task.task).map_err(DaemonError::from)? else {
            return Err(DaemonError::NoWorkingCopy { task }.into());
        };
        let removed_copy = self.listed_copy(&task.project, &copy)?;
        let uncommitted_changes = if worktree_remove.discard_uncommitted_changes {
            UncommittedChanges::Discard
        } else {
            UncommittedChanges::Keep
        };
        match copies.remove(task.task, uncommitted_changes) {
            Ok(()) => {}
            Err(CopyError::UncommittedChanges { .. }) => {
                return Err(DaemonError::CopyHoldsUncommittedChanges { task }.into());
            }
            Err(failure) => return Err(DaemonError::from(failure).into()),
        }
        let copy_removed = self.occurrence_of_task(
            &task,
            EventKind::CopyRemoved {
                directory: removed_copy.directory.clone(),
                after_days: None,
                checkpoint: None,
            },
        )?;
        self.record(&task.project, copy_removed, None)?;
        Answer::of(removed_copy)
    }

    fn queued_messages_of(&self, task: &TaskAddress) -> Result<Vec<ListedMessage>, DaemonError> {
        self.run(task)?
            .state
            .queued_messages()
            .into_iter()
            .map(|queued_message| {
                let text = match queued_message.text() {
                    Some(text) => self.text_for_the_human(&task.project, text)?,
                    None => String::new(),
                };
                Ok(ListedMessage {
                    number: queued_message.number(),
                    delivery: queued_message.delivery(),
                    text,
                })
            })
            .collect()
    }

    fn listed_copy(&self, project: &str, copy: &TaskCopy) -> Result<ListedCopy, DaemonError> {
        let task = TaskAddress {
            project: project.to_owned(),
            task: copy.task(),
        };
        Ok(ListedCopy {
            outcome: self.tasks.get(&task).and_then(|run| run.state.outcome()),
            project: task.project,
            task: task.task,
            directory: copy.directory().display().to_string(),
            branch: copy.branch().map(str::to_owned),
            uncommitted_changes: copy.has_uncommitted_changes()?,
            removal_date: None,
            kept_because: None,
        })
    }
}

fn refuse_empty_message(text: &str) -> Result<(), DaemonError> {
    if text.trim().is_empty() {
        Err(DaemonError::EmptyMessage)
    } else {
        Ok(())
    }
}
