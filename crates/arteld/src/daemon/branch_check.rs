use std::thread;

use artel_core::task::TaskCommand;
use artel_proto::{BranchCommit, BranchLag, CheckedBranch, EventKind, ShownCopy, TaskAddress};
use artel_worktree::{CopyError, TaskCopy, UnfinishedOperation};

use super::Daemon;
use super::command_lists::occurrence_that_came_late;
use super::task_execution::copy_of_task;
use crate::branch_point::BranchPoint;
use crate::daemon_error::DaemonError;
use crate::task_run::Work;
use crate::work_report::{WorkNews, WorkReport};

impl Daemon {
    pub(super) fn check_branch(&mut self, task: &TaskAddress) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let after_event = self.journal(&task.project)?.last_sequence_number();
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        let copy_in_the_journal = run
            .history
            .copy()
            .cloned()
            .ok_or_else(|| DaemonError::NoWorkingCopy { task: task.clone() })?;
        run.work = Some(Work::CheckingBranch { after_event });
        let task = task.clone();
        thread::spawn(move || {
            let checked_branch = copy_of_task(&copies, task.task)
                .and_then(|copy| checked_branch_in(&copy, &copy_in_the_journal))
                .map_err(|failure| failure.to_string());
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::BranchChecked {
                    after_event,
                    checked_branch,
                },
            });
        });
        Ok(())
    }

    pub(super) fn take_checked_branch(
        &mut self,
        task: &TaskAddress,
        after_event: u64,
        checked_branch: Result<CheckedBranch, String>,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let is_awaited = matches!(
            run.work,
            Some(Work::CheckingBranch { after_event: awaited }) if awaited == after_event
        );
        if is_awaited {
            run.work = None;
            let checked_branch =
                checked_branch.map_err(|failure| DaemonError::BranchNotChecked {
                    task: task.clone(),
                    failure,
                })?;
            self.handle(task, TaskCommand::RecordBranchCheck(checked_branch), None)?;
        } else if let Ok(checked_branch) = checked_branch {
            self.record(
                &task.project,
                occurrence_that_came_late(task, EventKind::BranchChecked(checked_branch)),
                None,
            )?;
        }
        Ok(())
    }
}

fn checked_branch_in(
    copy: &TaskCopy,
    copy_in_the_journal: &ShownCopy,
) -> Result<CheckedBranch, CopyError> {
    let BranchPoint { base, lag } = BranchPoint::of(copy, copy_in_the_journal)?;
    let branch_state = copy.branch_state(
        &copy_in_the_journal.branch,
        &base,
        &copy_in_the_journal.base,
    )?;
    Ok(CheckedBranch {
        current_branch: branch_state.current_branch,
        unfinished_operation: branch_state
            .unfinished_operation
            .map(UnfinishedOperation::git_command)
            .map(str::to_owned),
        uncommitted: branch_state.uncommitted_files,
        commits: branch_state
            .commits
            .into_iter()
            .map(|commit| BranchCommit {
                commit: commit.commit,
                author: commit.author,
                subject: commit.subject,
                earlier: commit.earlier,
            })
            .collect(),
        lag: lag
            .filter(|lag| lag.commits_behind > 0)
            .map(|lag| BranchLag {
                main_commit: lag.main_commit,
                commits_behind: u64::try_from(lag.commits_behind).unwrap_or(u64::MAX),
            }),
    })
}
