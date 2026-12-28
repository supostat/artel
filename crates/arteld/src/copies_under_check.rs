use std::path::Path;
use std::time::{Duration, Instant};

use artel_agents::Launcher;
use artel_core::environment::ListedEnvironment;
use artel_proto::{CheckStage, CheckedCopy, CopyProblem, MeasuredCommand, PlannedRuns};
use artel_worktree::{CopyError, ProjectCopies};

use crate::finished_command::FinishedCommand;
use crate::measured_run::MeasuredRun;
use crate::readiness_progress::ReadinessNews;
use crate::readiness_stop::ReadinessStop;
use crate::shell_command_run::ShellCommandRun;
use crate::taken_down_copy::TakenDownCopy;

pub struct CopiesUnderCheck<'check> {
    pub copies: &'check ProjectCopies,
    pub planned: &'check PlannedRuns,
    pub environment: &'check ListedEnvironment,
    pub stop: &'check ReadinessStop,
    pub launcher: &'check Launcher,
    pub tell: &'check dyn Fn(ReadinessNews),
}

impl CopiesUnderCheck<'_> {
    pub fn create(&self, copy: CheckedCopy, commit: &str) -> Result<(), Vec<CopyProblem>> {
        let directory = self.directory_of(copy);
        let Err(failure) = self.copies.create_for_the_check(directory, commit) else {
            return Ok(());
        };
        let mut problems = vec![CopyProblem::NotCreated {
            copy,
            failure: failure.to_string(),
        }];
        let is_created_in_part =
            matches!(self.copies.holds_a_copy_of_the_check(directory), Ok(true));
        if is_created_in_part {
            problems.extend(self.remove(copy));
        }
        Err(problems)
    }

    pub fn run(
        &self,
        copy: CheckedCopy,
        stage: CheckStage,
        commands: &[String],
    ) -> Vec<MeasuredRun> {
        let stop = self.stop.shell_stop_of(stage);
        let mut measured_runs = Vec::new();
        if commands.is_empty() || stop.is_requested() {
            return measured_runs;
        }
        (self.tell)(ReadinessNews::StageStarted { copy, stage });
        let stage_started = Instant::now();
        for command in commands {
            let shell_command_run = ShellCommandRun {
                command,
                directory: self.directory_of(copy),
                environment: self.environment,
                deadline: self.deadline_of_a_command(stage, stage_started),
                prints_the_test_count: stage == CheckStage::TestCount,
                stop,
                launcher: self.launcher,
            };
            let finished_command = shell_command_run.run(|pid, started_at| {
                (self.tell)(ReadinessNews::CommandStarted {
                    command: command.clone(),
                    pid,
                    started_at,
                });
            });
            if stop.is_requested() {
                break;
            }
            let measured_run = MeasuredRun {
                command: measured(copy, stage, &finished_command),
                printed: finished_command.printed.clone(),
                hint: finished_command.hint.clone(),
            };
            let ends_the_script = stage.is_a_copy_script() && !measured_run.command.is_green();
            (self.tell)(ReadinessNews::CommandFinished(finished_command));
            measured_runs.push(measured_run);
            if ends_the_script {
                break;
            }
        }
        measured_runs
    }

    pub fn take_down(&self, copy: CheckedCopy) -> TakenDownCopy {
        let commands: Vec<MeasuredCommand> = self
            .run(copy, CheckStage::Teardown, &self.planned.teardown)
            .into_iter()
            .map(|run| run.command)
            .collect();
        let mut problems = Vec::new();
        if !self.stop.is_abandoned() {
            problems.extend(
                commands
                    .iter()
                    .find(|command| !command.is_green())
                    .map(|failed| CopyProblem::TeardownFailed {
                        copy,
                        command: failed.command.clone(),
                    }),
            );
            problems.extend(self.remove(copy));
        }
        TakenDownCopy { commands, problems }
    }

    pub fn take_down_what_is_left(&self) -> Vec<CopyProblem> {
        [CheckedCopy::First, CheckedCopy::Second]
            .into_iter()
            .flat_map(|copy| {
                match self
                    .copies
                    .holds_a_copy_of_the_check(self.directory_of(copy))
                {
                    Ok(false) => Vec::new(),
                    Ok(true) => self.take_down(copy).problems,
                    Err(failure) => vec![self.not_removed(copy, &failure)],
                }
            })
            .collect()
    }

    fn remove(&self, copy: CheckedCopy) -> Option<CopyProblem> {
        self.copies
            .remove_after_the_check(self.directory_of(copy))
            .err()
            .map(|failure| self.not_removed(copy, &failure))
    }

    fn not_removed(&self, copy: CheckedCopy, failure: &CopyError) -> CopyProblem {
        CopyProblem::NotRemoved {
            copy,
            directory: self.directory_of(copy).display().to_string(),
            failure: failure.to_string(),
        }
    }

    fn directory_of(&self, copy: CheckedCopy) -> &Path {
        Path::new(match copy {
            CheckedCopy::First => &self.planned.first_copy,
            CheckedCopy::Second => &self.planned.second_copy,
        })
    }

    fn deadline_of_a_command(&self, stage: CheckStage, stage_started: Instant) -> Option<Instant> {
        let limits = self.planned.limits;
        if stage.is_a_copy_script() {
            stage_started.checked_add(Duration::from_millis(limits.copy_script_milliseconds))
        } else {
            Instant::now().checked_add(Duration::from_millis(limits.gate_command_milliseconds))
        }
    }
}

fn measured(
    copy: CheckedCopy,
    stage: CheckStage,
    finished_command: &FinishedCommand,
) -> MeasuredCommand {
    MeasuredCommand {
        copy,
        stage,
        command: finished_command.command.clone(),
        exit_code: finished_command.exit_code,
        timed_out: finished_command.timed_out,
        tests: finished_command.tests,
        duration_milliseconds: finished_command.duration_milliseconds,
    }
}
