use artel_core::task::StartOfWork;
use artel_proto::TaskAddress;

use super::Daemon;
use crate::daemon_error::DaemonError;
use crate::open_journal_question::OpenJournalQuestion;

impl Daemon {
    pub(super) fn start_of_work_in(&self, project: &str) -> StartOfWork {
        let unverified_journal = self
            .journal_questions
            .get(project)
            .and_then(OpenJournalQuestion::unverified_journal);
        if let Some(unverified) = unverified_journal {
            StartOfWork::WaitsForAnAnswerAboutTheJournal {
                found: unverified.number,
            }
        } else if self.waits_for_an_answer_about_files(project) {
            StartOfWork::WaitsForAnAnswerAboutFiles
        } else if self.waits_for_an_answer_about_processes(project) {
            StartOfWork::WaitsForAnAnswerAboutProcesses
        } else {
            StartOfWork::Allowed
        }
    }

    pub(super) fn refuse_a_task_with_unfinished_work_of_an_unverified_line(
        &self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        if self
            .run(task)?
            .holds_back_what_an_unverified_line_began(self.start_of_work_in(&task.project))
        {
            return Err(DaemonError::ProjectWaitsForAnAnswerAboutTheJournal {
                project: task.project.clone(),
            });
        }
        Ok(())
    }

    pub(super) fn refuse_new_work_in(&self, project: &str) -> Result<(), DaemonError> {
        match self.start_of_work_in(project) {
            StartOfWork::Allowed => Ok(()),
            StartOfWork::WaitsForAnAnswerAboutFiles => {
                Err(DaemonError::ProjectWaitsForAnAnswerAboutFiles {
                    project: project.to_owned(),
                })
            }
            StartOfWork::WaitsForAnAnswerAboutTheJournal { .. } => {
                Err(DaemonError::ProjectWaitsForAnAnswerAboutTheJournal {
                    project: project.to_owned(),
                })
            }
            StartOfWork::WaitsForAnAnswerAboutProcesses => {
                Err(DaemonError::ProjectWaitsForAnAnswerAboutProcesses {
                    project: project.to_owned(),
                })
            }
        }
    }
}
