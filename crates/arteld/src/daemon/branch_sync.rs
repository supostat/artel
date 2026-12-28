use std::thread;

use artel_core::task::{Effect, TaskCommand};
use artel_proto::{EventKind, FinishedSync, SyncMethod, TaskAddress};
use artel_worktree::{BranchSync, SyncOutcome, UndoneSync};

use super::Daemon;
use super::command_lists::occurrence_that_came_late;
use super::task_execution::copy_of_task;
use crate::branch_sync_watch::BranchSyncWatch;
use crate::copy_script_run::CopyScriptRun;
use crate::daemon_error::DaemonError;
use crate::task_run::{TaskRun, Work};
use crate::work_report::{WorkNews, WorkReport};

impl Daemon {
    pub(super) fn synchronize_branch(
        &mut self,
        task: &TaskAddress,
        method: SyncMethod,
        main_commit: String,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let time_limit = self.project_settings(&task.project)?.copy_script_timeout();
        let after_event = self.journal(&task.project)?.last_sequence_number();
        let launcher = self.launcher_of_commands(task);
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        let branch_of_the_task = branch_in_the_journal(task, run)?;
        let (sync, git) = CopyScriptRun::with_its_watch(time_limit, launcher);
        run.work = Some(Work::SynchronizingBranch(sync));
        let watch = BranchSyncWatch {
            git,
            task: task.clone(),
            method,
            main_commit: main_commit.clone(),
            after_event,
            reports: reports.clone(),
        };
        let task = task.clone();
        thread::spawn(move || {
            let outcome = copy_of_task(&copies, task.task)
                .and_then(|copy| {
                    BranchSync::new(&copy, &branch_of_the_task, after_event).run(
                        method_in_git(method),
                        &main_commit,
                        &watch,
                    )
                })
                .map_err(|failure| failure.to_string());
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::BranchSyncFinished(outcome),
            });
        });
        Ok(())
    }

    pub(super) fn undo_the_unfinished_sync(
        &mut self,
        task: &TaskAddress,
        after_event: u64,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        let branch_of_the_task = branch_in_the_journal(task, run)?;
        run.work = Some(Work::UndoingSync);
        let task = task.clone();
        thread::spawn(move || {
            let outcome = copies
                .of_task(task.task)
                .and_then(|copy| match copy {
                    Some(copy) => BranchSync::new(&copy, &branch_of_the_task, after_event)
                        .undo_after_killed_git(),
                    None => Ok(()),
                })
                .map(|()| SyncOutcome::Stopped)
                .map_err(|failure| failure.to_string());
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::BranchSyncFinished(outcome),
            });
        });
        Ok(())
    }

    pub(super) fn take_started_sync(
        &mut self,
        task: &TaskAddress,
        branch_sync_started: EventKind,
    ) -> Result<(), DaemonError> {
        let is_still_awaited = matches!(
            self.run(task)?.state.pending_effects().first(),
            Some(Effect::SynchronizeBranch { .. })
        );
        let occurrence = if is_still_awaited {
            self.occurrence_of_task(task, branch_sync_started)?
        } else {
            occurrence_that_came_late(task, branch_sync_started)
        };
        self.record(&task.project, occurrence, None)?;
        Ok(())
    }

    pub(super) fn take_finished_sync(
        &mut self,
        task: &TaskAddress,
        outcome: Result<SyncOutcome, String>,
    ) -> Result<(), DaemonError> {
        self.run_mut(task)?.work = None;
        let (finished_sync, output) =
            match outcome.map_err(|failure| DaemonError::BranchNotSynchronized {
                task: task.clone(),
                failure,
            })? {
                SyncOutcome::Synchronized { commit } => {
                    (FinishedSync::Synchronized { commit }, String::new())
                }
                SyncOutcome::Undone(UndoneSync {
                    conflicting_files,
                    timed_out,
                    output,
                }) => (
                    FinishedSync::Undone {
                        conflicting_files,
                        timed_out,
                    },
                    output,
                ),
                SyncOutcome::Stopped => (FinishedSync::Stopped, String::new()),
            };
        self.handle(
            task,
            TaskCommand::RecordBranchSync(finished_sync),
            Some(output.as_bytes()),
        )?;
        Ok(())
    }
}

fn branch_in_the_journal(task: &TaskAddress, run: &TaskRun) -> Result<String, DaemonError> {
    run.history
        .copy()
        .map(|copy| copy.branch.clone())
        .ok_or_else(|| DaemonError::NoWorkingCopy { task: task.clone() })
}

fn method_in_git(method: SyncMethod) -> artel_worktree::SyncMethod {
    match method {
        SyncMethod::Rebase => artel_worktree::SyncMethod::Rebase,
        SyncMethod::Merge => artel_worktree::SyncMethod::Merge,
    }
}
