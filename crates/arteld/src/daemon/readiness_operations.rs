use std::fs;
use std::io;
use std::thread;

use artel_core::readiness::{ProjectGates, VARIABLE_WITH_THE_STACK_NAME};
use artel_proto::{
    CheckedProject, EventKind, Occurrence, ReadinessCancellation, ReadinessReport, ResponseError,
    RunningReadinessCheck,
};
use jiff::Timestamp;

use super::{Answer, Daemon};
use crate::daemon_error::DaemonError;
use crate::readiness_check::ReadinessCheck;
use crate::readiness_history::ReadinessHistory;
use crate::readiness_progress::{ReadinessNews, ReadinessProgress};

impl Daemon {
    pub(super) fn check_project(
        &mut self,
        checked_project: CheckedProject,
    ) -> Result<Answer, ResponseError> {
        let CheckedProject { project } = checked_project;
        self.journal(&project)?;
        if let Some(started_by_event) = self.running_readiness_checks.get(&project) {
            return Answer::of(RunningReadinessCheck {
                started_by_event: *started_by_event,
                was_already_running: true,
            });
        }
        let check = self.readiness_check_of(&project)?;
        let started_by_event = self
            .record_kind(&project, EventKind::ReadinessStarted)?
            .sequence_number;
        self.running_readiness_checks
            .insert(project.clone(), started_by_event);
        let progress = self.readiness_progress.clone();
        thread::spawn(move || {
            check.run(|news| {
                let _daemon_may_be_stopping = progress.send(ReadinessProgress {
                    project: project.clone(),
                    started_by_event,
                    news,
                });
            });
        });
        Answer::of(RunningReadinessCheck {
            started_by_event,
            was_already_running: false,
        })
    }

    pub(super) fn stop_project_check(
        &mut self,
        checked_project: &CheckedProject,
    ) -> Result<Answer, ResponseError> {
        let project = &checked_project.project;
        self.journal(project)?;
        let Some(started_by_event) = self.running_readiness_checks.remove(project) else {
            return Err(DaemonError::NoRunningReadinessCheck {
                project: project.clone(),
            }
            .into());
        };
        self.record_kind(
            project,
            EventKind::ReadinessCancelled {
                reason: ReadinessCancellation::StoppedByTheHuman,
            },
        )?;
        Answer::of(RunningReadinessCheck {
            started_by_event,
            was_already_running: true,
        })
    }

    pub(super) fn show_readiness(
        &self,
        checked_project: &CheckedProject,
    ) -> Result<Answer, ResponseError> {
        let project = &checked_project.project;
        let journal = self.journal(project)?;
        let Some(report) = self
            .readiness
            .get(project)
            .and_then(ReadinessHistory::last_report)
        else {
            return Err(DaemonError::NoReadinessReport {
                project: project.clone(),
            }
            .into());
        };
        let draft = journal
            .read_body(&report.draft)
            .map_err(DaemonError::from)?;
        Answer::of(ReadinessReport {
            finished_at: report.finished_at,
            quick: report.quick.clone(),
            runs: report.runs.clone(),
            draft: String::from_utf8_lossy(&draft).into_owned(),
        })
    }

    pub fn take_readiness_progress(&mut self, progress: ReadinessProgress) {
        let ReadinessProgress {
            project,
            started_by_event,
            news,
        } = progress;
        if self.running_readiness_checks.get(&project) != Some(&started_by_event) {
            return;
        }
        if let Err(failure) = self.record_readiness_news(&project, news) {
            eprintln!(
                "arteld: the readiness check of project {project} was not recorded: {failure}"
            );
            self.running_readiness_checks.remove(&project);
        }
    }

    pub(super) fn cancel_the_readiness_checks_nobody_leads(&mut self) -> Result<(), DaemonError> {
        let projects: Vec<String> = self
            .readiness
            .iter()
            .filter(|(project, history)| {
                history.has_an_unfinished_check()
                    && !self.running_readiness_checks.contains_key(*project)
            })
            .map(|(project, _)| project.clone())
            .collect();
        for project in projects {
            self.record_kind(
                &project,
                EventKind::ReadinessCancelled {
                    reason: ReadinessCancellation::LeftByTheDaemon,
                },
            )?;
        }
        Ok(())
    }

    fn readiness_check_of(&self, project: &str) -> Result<ReadinessCheck, DaemonError> {
        let Some(registered) = self.settings.project(project) else {
            return Err(DaemonError::UnknownProject {
                project: project.to_owned(),
            });
        };
        let project_directory = self.data_directory.project_directory(project)?;
        let project_settings = self.project_settings(project)?;
        let config_file = project_directory.config_file();
        let config_of_the_human = match fs::read_to_string(&config_file) {
            Ok(config) => Some(config),
            Err(source) if source.kind() == io::ErrorKind::NotFound => None,
            Err(source) => return Err(DaemonError::io(&config_file)(source)),
        };
        Ok(ReadinessCheck {
            repository: registered.path().to_owned(),
            copies: self.copies_of(project)?,
            config_of_the_human,
            quick_check_of_the_config: project_settings.quick_check().to_vec(),
            gates_of_the_templates: ProjectGates::read(
                &project_directory,
                project_settings.roles(),
            )?,
            stack_name_in_the_environment: std::env::var(VARIABLE_WITH_THE_STACK_NAME).ok(),
            open_tasks: self
                .tasks
                .iter()
                .filter(|(task, run)| task.project == project && run.state.outcome().is_none())
                .map(|(task, _)| task.task)
                .collect(),
        })
    }

    fn record_readiness_news(
        &mut self,
        project: &str,
        news: ReadinessNews,
    ) -> Result<(), DaemonError> {
        let (kind, draft) = match news {
            ReadinessNews::PointsFound(points) => (EventKind::ReadinessPointsFound(*points), None),
            ReadinessNews::Finished { runs, draft } => {
                (EventKind::ReadinessFinished(runs), Some(draft))
            }
            ReadinessNews::Failed { failure } => (
                EventKind::ReadinessCancelled {
                    reason: ReadinessCancellation::Failed { failure },
                },
                None,
            ),
        };
        let ends_the_check = !matches!(kind, EventKind::ReadinessPointsFound(_));
        self.record(
            project,
            Occurrence::new(Timestamp::now(), kind),
            draft.as_deref().map(str::as_bytes),
        )?;
        if ends_the_check {
            self.running_readiness_checks.remove(project);
        }
        Ok(())
    }
}
