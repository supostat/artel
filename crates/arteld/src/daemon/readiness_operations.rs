use std::env;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use artel_agents::{LaunchOwner, Launcher};
use artel_core::environment::ListedEnvironment;
use artel_core::readiness::ProjectGates;
use artel_core::settings::ProjectSettings;
use artel_proto::{
    CheckKind, CheckedProject, CopyProblem, EventKind, Occurrence, PlannedRuns,
    ReadinessCancellation, ReadinessReport, ResponseError, RunLimits, RunningReadinessCheck,
};
use artel_worktree::{CopySettings, ProjectCopies};
use jiff::Timestamp;

use super::{Answer, Daemon};
use crate::copies_of_the_check::CopiesOfTheCheck;
use crate::daemon_error::DaemonError;
use crate::led_readiness_check::LedReadinessCheck;
use crate::readiness_check::ReadinessCheck;
use crate::readiness_cleanup::ReadinessCleanup;
use crate::readiness_history::ReadinessHistory;
use crate::readiness_progress::{ReadinessNews, ReadinessProgress};
use crate::readiness_stop::ReadinessStop;

impl Daemon {
    pub(super) fn check_project(
        &mut self,
        checked_project: CheckedProject,
    ) -> Result<Answer, ResponseError> {
        let CheckedProject { project } = checked_project;
        self.journal(&project)?;
        if let Some(running_check) = self.running_readiness_checks.get(&project) {
            if running_check.is_ending() {
                return Err(DaemonError::ReadinessCheckIsEnding { project }.into());
            }
            return Answer::of(RunningReadinessCheck {
                started_by_event: running_check.started_by_event(),
                was_already_running: true,
            });
        }
        self.refuse_new_work_in(&project)?;
        let stop = Arc::new(ReadinessStop::default());
        let check = self.readiness_check_of(&project, Arc::clone(&stop))?;
        let started_by_event = self
            .record_kind(&project, EventKind::ReadinessStarted)?
            .sequence_number;
        let tell = self.lead_the_check(&project, started_by_event, stop);
        thread::spawn(move || check.run(tell));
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
        let Some(running_check) = self.running_readiness_checks.get(project) else {
            return Err(DaemonError::NoRunningReadinessCheck {
                project: project.clone(),
            }
            .into());
        };
        running_check.cancel(ReadinessCancellation::StoppedByTheHuman);
        Answer::of(RunningReadinessCheck {
            started_by_event: running_check.started_by_event(),
            was_already_running: true,
        })
    }

    pub(super) fn show_readiness(
        &self,
        checked_project: &CheckedProject,
    ) -> Result<Answer, ResponseError> {
        let project = &checked_project.project;
        self.journal(project)?;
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
        Answer::of(ReadinessReport {
            finished_at: report.finished_at,
            quick: report.quick.clone(),
            runs: report.runs.clone(),
            draft: self.text_for_the_human(project, &report.draft)?,
        })
    }

    pub fn take_readiness_progress(&mut self, progress: ReadinessProgress) {
        self.look_at_the_files_and_go_on();
        let ReadinessProgress {
            project,
            started_by_event,
            news,
        } = progress;
        let is_led = self
            .running_readiness_checks
            .get(&project)
            .is_some_and(|check| check.started_by_event() == started_by_event);
        if !is_led {
            return;
        }
        if news.ends_the_check() {
            self.running_readiness_checks.remove(&project);
        }
        if self.settings.project(&project).is_none() {
            return;
        }
        if let Err(failure) = self.record_readiness_news(&project, news) {
            eprintln!(
                "arteld: the readiness check of project {project} was not recorded: {failure}"
            );
            if let Some(check) = self.running_readiness_checks.get(&project) {
                check.cancel(ReadinessCancellation::Failed {
                    failure: failure.to_string(),
                });
            }
        }
    }

    pub(super) fn holds_an_interrupted_check_until_the_answer(&self, project: &str) -> bool {
        self.readiness
            .get(project)
            .and_then(ReadinessHistory::unfinished_check)
            .is_some_and(|check| {
                self.start_of_work_in(project)
                    .waits_for_an_answer_about_the_event(check.started_by_event)
            })
    }

    pub(super) fn cancel_the_readiness_checks_nobody_leads(&mut self) -> Result<(), DaemonError> {
        let left_checks: Vec<(String, u64, Option<PlannedRuns>)> = self
            .readiness
            .iter()
            .filter(|(project, _)| !self.running_readiness_checks.contains_key(*project))
            .filter(|(project, _)| !self.holds_an_interrupted_check_until_the_answer(project))
            .filter_map(|(project, history)| Some((project, history.unfinished_check()?)))
            .map(|(project, check)| {
                (
                    project.clone(),
                    check.started_by_event,
                    check.planned_runs.clone(),
                )
            })
            .collect();
        for (project, started_by_event, planned_runs) in left_checks {
            let is_known_only_from_an_unverified_line = self
                .accepted_journal_with_the_event(&project, started_by_event)
                .is_some();
            if is_known_only_from_an_unverified_line {
                self.clear_away_by_the_settings(&project, started_by_event, planned_runs.as_ref())?;
                continue;
            }
            match planned_runs {
                Some(planned) => {
                    self.clear_away_the_copies(&project, started_by_event, planned, Vec::new())?;
                }
                None => self.record_the_check_left_by_the_daemon(&project, Vec::new())?,
            }
        }
        Ok(())
    }

    fn clear_away_by_the_settings(
        &mut self,
        project: &str,
        started_by_event: u64,
        unverified: Option<&PlannedRuns>,
    ) -> Result<(), DaemonError> {
        let folders_left_alone = |copies: &CopiesOfTheCheck| {
            unverified
                .map(|runs| copies.other_folders_named_in(runs))
                .unwrap_or_default()
        };
        match self.teardown_planned_by_the_settings(project) {
            Ok(planned) => {
                let copies = CopiesOfTheCheck::of(&planned);
                self.clear_away_the_copies(
                    project,
                    started_by_event,
                    planned,
                    folders_left_alone(&copies),
                )
            }
            Err(failure) => {
                let copies =
                    CopiesOfTheCheck::computed_for(&self.copies_without_the_settings_of(project)?)?;
                let mut copy_problems = copies.left_because(&failure.to_string());
                copy_problems.extend(folders_left_alone(&copies));
                self.record_the_check_left_by_the_daemon(project, copy_problems)
            }
        }
    }

    fn teardown_planned_by_the_settings(&self, project: &str) -> Result<PlannedRuns, DaemonError> {
        let copies = self.copies_of(project)?;
        let project_settings = self.project_settings(project)?;
        let CopiesOfTheCheck { first, second } = CopiesOfTheCheck::computed_for(&copies)?;
        Ok(PlannedRuns {
            first_copy: first,
            second_copy: second,
            setup: Vec::new(),
            gate: Vec::new(),
            teardown: copies.teardown().to_vec(),
            environment_variables: project_settings.environment_variables().to_vec(),
            limits: limits_of_the_runs(&project_settings),
        })
    }

    fn record_the_check_left_by_the_daemon(
        &mut self,
        project: &str,
        copy_problems: Vec<CopyProblem>,
    ) -> Result<(), DaemonError> {
        self.record_kind(
            project,
            EventKind::ReadinessCancelled {
                reason: ReadinessCancellation::LeftByTheDaemon,
                copy_problems,
            },
        )?;
        Ok(())
    }

    fn copies_without_the_settings_of(&self, project: &str) -> Result<ProjectCopies, DaemonError> {
        let Some(registered) = self.settings.project(project) else {
            return Err(DaemonError::UnknownProject {
                project: project.to_owned(),
            });
        };
        Ok(ProjectCopies::new(
            project,
            registered.path(),
            self.data_directory
                .project_directory(project)?
                .worktrees_directory(),
            CopySettings::without_a_section()?,
        ))
    }

    fn clear_away_the_copies(
        &mut self,
        project: &str,
        started_by_event: u64,
        planned: PlannedRuns,
        folders_left_alone: Vec<CopyProblem>,
    ) -> Result<(), DaemonError> {
        let copies = self.copies_without_the_settings_of(project)?;
        let reason = ReadinessCancellation::LeftByTheDaemon;
        let stop = Arc::new(ReadinessStop::default());
        stop.cancel(reason.clone());
        let cleanup = ReadinessCleanup {
            copies,
            environment: ListedEnvironment::of_commands(
                &planned.environment_variables,
                env::vars_os(),
            ),
            planned,
            stop: Arc::clone(&stop),
            launcher: self.launcher_of_the_readiness_check(project),
            reason,
            folders_left_alone,
        };
        let tell = self.lead_the_check(project, started_by_event, stop);
        thread::spawn(move || cleanup.run(tell));
        Ok(())
    }

    fn lead_the_check(
        &mut self,
        project: &str,
        started_by_event: u64,
        stop: Arc<ReadinessStop>,
    ) -> impl Fn(ReadinessNews) + Send + use<> {
        self.running_readiness_checks.insert(
            project.to_owned(),
            LedReadinessCheck::new(started_by_event, stop),
        );
        let progress = self.readiness_progress.clone();
        let project = project.to_owned();
        move |news| {
            let _daemon_may_be_stopping = progress.send(ReadinessProgress {
                project: project.clone(),
                started_by_event,
                news,
            });
        }
    }

    fn readiness_check_of(
        &self,
        project: &str,
        stop: Arc<ReadinessStop>,
    ) -> Result<ReadinessCheck, DaemonError> {
        let Some(registered) = self.settings.project(project) else {
            return Err(DaemonError::UnknownProject {
                project: project.to_owned(),
            });
        };
        let project_directory = self.data_directory.project_directory(project)?;
        let project_settings = self.project_settings(project)?;
        let config_file = project_directory.config_file();
        let config_of_the_human = self
            .accepted_files
            .text_of(&config_file)
            .map_err(DaemonError::io(&config_file))?
            .map(str::to_owned);
        Ok(ReadinessCheck {
            repository: registered.path().to_owned(),
            copies: self.copies_of(project)?,
            config_of_the_human,
            quick_check_of_the_config: project_settings.quick_check().to_vec(),
            gates_of_the_templates: ProjectGates::read(
                &project_directory,
                &self.accepted_files,
                project_settings.roles(),
            )?,
            environment: self.environment_of_commands(project)?,
            open_tasks: self
                .tasks
                .iter()
                .filter(|(task, run)| task.project == project && run.state.outcome().is_none())
                .map(|(task, _)| task.task)
                .collect(),
            test_count_of_the_config: project_settings.test_count_command().map(str::to_owned),
            output_tail_lines: project_settings.gate_output_tail(),
            limits: limits_of_the_runs(&project_settings),
            quick_check_limit_milliseconds: milliseconds_of(project_settings.quick_check_timeout()),
            stop,
            launcher: self.launcher_of_the_readiness_check(project),
        })
    }

    fn launcher_of_the_readiness_check(&self, project: &str) -> Launcher {
        self.launched_processes
            .launcher_for(LaunchOwner::ReadinessCheckOfTheProject {
                project: project.to_owned(),
            })
    }

    fn record_readiness_news(
        &mut self,
        project: &str,
        news: ReadinessNews,
    ) -> Result<(), DaemonError> {
        let (kind, duration_milliseconds, body) = match news {
            ReadinessNews::PointsFound(points) => {
                (EventKind::ReadinessPointsFound(*points), None, None)
            }
            ReadinessNews::RunsPlanned(planned_runs) => {
                (EventKind::ReadinessRunsPlanned(planned_runs), None, None)
            }
            ReadinessNews::StageStarted { copy, stage } => {
                (EventKind::ReadinessStageStarted { copy, stage }, None, None)
            }
            ReadinessNews::CommandStarted {
                command,
                pid,
                started_at,
            } => (
                EventKind::CheckCommandStarted {
                    check: CheckKind::Readiness,
                    command,
                    pid,
                    started_at,
                },
                None,
                None,
            ),
            ReadinessNews::CommandFinished(finished_command) => {
                let output = finished_command.output();
                (
                    EventKind::CheckCommandFinished {
                        check: CheckKind::Readiness,
                        command: finished_command.command,
                        exit_code: finished_command.exit_code,
                        timed_out: finished_command.timed_out,
                        tests: finished_command.tests,
                    },
                    Some(finished_command.duration_milliseconds),
                    Some(output).filter(|output| !output.is_empty()),
                )
            }
            ReadinessNews::Finished { runs, draft } => {
                (EventKind::ReadinessFinished(*runs), None, Some(draft))
            }
            ReadinessNews::Cancelled {
                reason,
                copy_problems,
            } => (
                EventKind::ReadinessCancelled {
                    reason,
                    copy_problems,
                },
                None,
                None,
            ),
        };
        self.record(
            project,
            Occurrence {
                duration_milliseconds,
                ..Occurrence::new(Timestamp::now(), kind)
            },
            body.as_deref().map(str::as_bytes),
        )?;
        Ok(())
    }
}

fn limits_of_the_runs(project_settings: &ProjectSettings) -> RunLimits {
    RunLimits {
        copy_script_milliseconds: milliseconds_of(project_settings.copy_script_timeout()),
        gate_command_milliseconds: milliseconds_of(project_settings.gate_timeout()),
    }
}

fn milliseconds_of(time_limit: Duration) -> u64 {
    u64::try_from(time_limit.as_millis()).unwrap_or(u64::MAX)
}
