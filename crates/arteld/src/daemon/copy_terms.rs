use std::path::Path;
use std::thread;

use artel_core::settings::CopyTerm;
use artel_proto::{ContinuedTask, EventKind, TaskAddress};
use artel_worktree::TaskCopy;
use jiff::{SignedDuration, Timestamp};
use tokio::time::Instant;

use super::Daemon;
use crate::copy_removal::CopyRemoval;
use crate::daemon_error::DaemonError;
use crate::dated_copy::DatedCopy;
use crate::expired_copy::ExpiredCopy;
use crate::recorded_closing::RecordedClosing;
use crate::task_run::Work;
use crate::work_report::{WorkNews, WorkReport};

const GRACE_AFTER_A_CHANGE_OF_THE_SETTINGS: SignedDuration = SignedDuration::from_hours(1);

impl Daemon {
    pub fn next_look_at_the_copy_terms(&self) -> Option<Instant> {
        self.copy_term_watch.next_round()
    }

    pub fn look_at_the_copy_terms(&mut self) {
        self.copy_term_watch.begin_a_round();
        self.remove_the_next_copy_whose_term_is_over();
    }

    pub(super) fn remove_the_next_copy_whose_term_is_over(&mut self) {
        loop {
            let now = Timestamp::now();
            let (dated_copies, projects_without_dates) = self.dated_copies();
            match self.take_in_the_changes_of_the_settings() {
                Ok(false) => {}
                Ok(true) => {
                    self.drive_every_task();
                    continue;
                }
                Err(failure) => {
                    eprintln!(
                        "arteld: the terms of the working copies could not be checked: {failure}"
                    );
                    self.copy_term_watch.rest_until(None);
                    return;
                }
            }
            let next_copy = dated_copies.iter().find(|copy| {
                copy.removal_date <= now && !self.copy_term_watch.has_taken_up(&copy.task)
            });
            let Some(expired) = next_copy else {
                for (project, failure) in projects_without_dates {
                    eprintln!(
                        "arteld: the terms of the working copies of project `{project}` could not \
                         be checked: {failure}"
                    );
                }
                self.copy_term_watch.rest_until(
                    dated_copies
                        .iter()
                        .map(|copy| copy.removal_date)
                        .filter(|removal_date| *removal_date > now)
                        .min(),
                );
                return;
            };
            self.copy_term_watch.take_up(expired.task.clone());
            match self.begin_the_removal_of(expired) {
                Ok(()) => return,
                Err(failure) => eprintln!(
                    "arteld: the working copy of task {} could not be removed: {failure}",
                    expired.task
                ),
            }
        }
    }

    fn begin_the_removal_of(&mut self, expired: &DatedCopy) -> Result<(), DaemonError> {
        let task = expired.task.clone();
        let expired_copy = self.expired_copy_of(&task)?;
        let reports = self.reports.clone();
        self.run_mut(&task)?.work = Some(Work::RemovingCopy {
            after_days: expired.term.days(),
        });
        thread::spawn(move || {
            let removal = expired_copy.remove();
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::CopyRemovalFinished(removal),
            });
        });
        Ok(())
    }

    pub(super) fn take_finished_removal(
        &mut self,
        task: &TaskAddress,
        removal: CopyRemoval,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let Some(Work::RemovingCopy { after_days }) = run.work else {
            return Ok(());
        };
        run.work = None;
        self.record_the_removal_by_term(task, Some(after_days), removal)
    }

    fn record_the_removal_by_term(
        &mut self,
        task: &TaskAddress,
        after_days: Option<u64>,
        removal: CopyRemoval,
    ) -> Result<(), DaemonError> {
        let history = &self.run(task)?.history;
        let Some(copy_in_the_journal) = history.copy() else {
            return Ok(());
        };
        let kind = match removal {
            CopyRemoval::Removed { checkpoint } => EventKind::CopyRemoved {
                directory: copy_in_the_journal.directory.clone(),
                after_days,
                checkpoint,
            },
            CopyRemoval::Kept { reason } if history.reason_the_copy_is_kept() == Some(&reason) => {
                return Ok(());
            }
            CopyRemoval::Kept { reason } => EventKind::CopyKept { reason },
        };
        let occurrence = self.occurrence_of_task(task, kind)?;
        self.record(&task.project, occurrence, None)?;
        Ok(())
    }

    pub(super) fn record_the_copies_removed_right_before_the_stop(&mut self) {
        let tasks_without_the_directory_of_their_copy: Vec<TaskAddress> = self
            .tasks
            .iter()
            .filter(|(_, run)| {
                run.history
                    .copy()
                    .is_some_and(|copy| !Path::new(&copy.directory).exists())
            })
            .map(|(task, _)| task.clone())
            .collect();
        for task in &tasks_without_the_directory_of_their_copy {
            if let Err(failure) = self.record_the_copy_gone_after_its_checkpoint(task) {
                eprintln!(
                    "arteld: the removed copy of task {task} could not be recorded: {failure}"
                );
            }
        }
    }

    fn record_the_copy_gone_after_its_checkpoint(
        &mut self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        let Some(start_of_the_term) = self.start_of_the_term_of(task) else {
            return Ok(());
        };
        let expired_copy = self.expired_copy_of(task)?;
        if !expired_copy.is_gone_after_its_checkpoint()? {
            return Ok(());
        }
        let days_of_the_term_that_is_over = self
            .project_settings(&task.project)?
            .copy_term()
            .filter(|term| {
                term.end_after(start_of_the_term)
                    .is_some_and(|end| end <= Timestamp::now())
            })
            .map(CopyTerm::days);
        self.record_the_removal_by_term(task, days_of_the_term_that_is_over, expired_copy.remove())
    }

    pub(super) fn refuse_a_copy_that_is_being_removed(
        &self,
        task_with_the_copy: &TaskAddress,
    ) -> Result<(), DaemonError> {
        if self.copy_is_being_removed(task_with_the_copy) {
            return Err(DaemonError::CopyIsBeingRemoved {
                task: task_with_the_copy.clone(),
            });
        }
        Ok(())
    }

    pub(super) fn copy_is_being_removed(&self, task_with_the_copy: &TaskAddress) -> bool {
        self.tasks
            .get(task_with_the_copy)
            .is_some_and(|run| matches!(run.work, Some(Work::RemovingCopy { .. })))
    }

    pub(super) fn reason_to_keep(
        &self,
        copy: &TaskCopy,
        dated_copy: &DatedCopy,
    ) -> Result<Option<String>, DaemonError> {
        let expired_copy = self.expired_copy_of(&dated_copy.task)?;
        if let Some(problem) = expired_copy.teardown_problem_of_a_copy_on_the_disk() {
            return Ok(Some(problem.clone()));
        }
        if let Err(locked) = copy.refuse_a_lock() {
            return Ok(Some(locked.to_string()));
        }
        let history = &self.run(&dated_copy.task)?.history;
        Ok(history
            .reason_the_copy_is_kept()
            .filter(|_| dated_copy.removal_date <= Timestamp::now())
            .cloned())
    }

    fn expired_copy_of(&self, task: &TaskAddress) -> Result<ExpiredCopy, DaemonError> {
        let history = &self.run(task)?.history;
        let Some(copy_in_the_journal) = history.copy() else {
            return Err(DaemonError::NoWorkingCopy { task: task.clone() });
        };
        Ok(ExpiredCopy {
            copies: self.copies_of(&task.project)?,
            task: task.task,
            directory: Path::new(&copy_in_the_journal.directory).to_owned(),
            branch: copy_in_the_journal.branch.clone(),
            teardown_problem: history.problem_of_the_teardown(),
        })
    }

    fn dated_copies(&self) -> (Vec<DatedCopy>, Vec<(String, DaemonError)>) {
        let mut dated_copies = Vec::new();
        let mut projects_without_dates = Vec::new();
        for (project, _) in self.journals_of_registered_projects() {
            match self.dated_copies_of(project) {
                Ok(copies_of_the_project) => dated_copies.extend(copies_of_the_project),
                Err(failure) => projects_without_dates.push((project.clone(), failure)),
            }
        }
        (dated_copies, projects_without_dates)
    }

    pub(super) fn dated_copies_of(&self, project: &str) -> Result<Vec<DatedCopy>, DaemonError> {
        let starts_of_the_terms: Vec<(&TaskAddress, Timestamp)> = self
            .tasks
            .iter()
            .filter(|(task, run)| task.project == project && run.history.copy().is_some())
            .filter_map(|(task, _)| Some((task, self.start_of_the_term_of(task)?)))
            .collect();
        if starts_of_the_terms.is_empty() {
            return Ok(Vec::new());
        }
        let Some(term) = self.project_settings(project)?.copy_term() else {
            return Ok(Vec::new());
        };
        let Some(end_of_the_grace) = self.end_of_the_grace_in(project) else {
            return Ok(Vec::new());
        };
        Ok(starts_of_the_terms
            .into_iter()
            .filter_map(|(task, start_of_the_term)| {
                Some(DatedCopy {
                    task: task.clone(),
                    term,
                    removal_date: term.end_after(start_of_the_term)?.max(end_of_the_grace),
                })
            })
            .collect())
    }

    fn end_of_the_grace_in(&self, project: &str) -> Option<Timestamp> {
        self.settings_histories
            .get(project)?
            .first_sight_of(self.accepted_files.revision()?)?
            .checked_add(GRACE_AFTER_A_CHANGE_OF_THE_SETTINGS)
            .ok()
    }

    fn start_of_the_term_of(&self, task_with_the_copy: &TaskAddress) -> Option<Timestamp> {
        let project = &task_with_the_copy.project;
        let start_of_work = self.start_of_work_in(project);
        let closings: Option<Vec<Timestamp>> = self
            .tasks
            .iter()
            .filter(|(task, run)| {
                task.project == *project
                    && (task.task == task_with_the_copy.task
                        || run
                            .history
                            .takeover_not_finished()
                            .map(ContinuedTask::task_with_the_copy)
                            == Some(task_with_the_copy.task))
            })
            .map(|(_, run)| {
                run.closing_with_nothing_left_to_do(start_of_work)
                    .map(|closing| self.start_of_the_term_after(project, closing))
            })
            .collect();
        closings?.into_iter().max()
    }

    fn start_of_the_term_after(&self, project: &str, closing: RecordedClosing) -> Timestamp {
        self.accepted_journal_with_the_event(project, closing.by_event)
            .map_or(closing.closed_at, |accepted| accepted.accepted_at)
    }
}
