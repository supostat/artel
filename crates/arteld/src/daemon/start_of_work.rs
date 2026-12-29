use artel_core::task::StartOfWork;

use super::Daemon;
use crate::daemon_error::DaemonError;

impl Daemon {
    pub(super) fn start_of_work_in(&self, project: &str) -> StartOfWork {
        if self.waits_for_an_answer_about_the_journal(project) {
            StartOfWork::WaitsForAnAnswerAboutTheJournal
        } else if self.waits_for_an_answer_about_files(project) {
            StartOfWork::WaitsForAnAnswerAboutFiles
        } else {
            StartOfWork::Allowed
        }
    }

    pub(super) fn refuse_new_work_in(&self, project: &str) -> Result<(), DaemonError> {
        match self.start_of_work_in(project) {
            StartOfWork::Allowed => Ok(()),
            StartOfWork::WaitsForAnAnswerAboutFiles => {
                Err(DaemonError::ProjectWaitsForAnAnswerAboutFiles {
                    project: project.to_owned(),
                })
            }
            StartOfWork::WaitsForAnAnswerAboutTheJournal => {
                Err(DaemonError::ProjectWaitsForAnAnswerAboutTheJournal {
                    project: project.to_owned(),
                })
            }
        }
    }
}
