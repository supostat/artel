use std::time::Duration;

use artel_core::task::TaskCommand;
use artel_proto::{EventKind, Occurrence, TaskAddress};
use jiff::Timestamp;

use super::Daemon;
use super::task_execution::directory_of_the_copy;
use crate::command_list_run::CommandListRun;
use crate::command_purpose::CommandPurpose;
use crate::command_time_limit::CommandTimeLimit;
use crate::commands_to_run::CommandsToRun;
use crate::daemon_error::DaemonError;
use crate::finished_command::FinishedCommand;
use crate::task_run::Work;

impl Daemon {
    pub(super) fn run_base_gate(
        &mut self,
        task: &TaskAddress,
        commands: Vec<String>,
    ) -> Result<(), DaemonError> {
        let time_limit_of_a_command = self.project_settings(&task.project)?.gate_timeout();
        self.run_commands(
            task,
            CommandPurpose::BaseGate,
            commands,
            CommandTimeLimit::OfEachCommand(time_limit_of_a_command),
        )
    }

    pub(super) fn check_condition(
        &mut self,
        task: &TaskAddress,
        step: String,
        commands: Vec<String>,
    ) -> Result<(), DaemonError> {
        let time_limit_of_a_command = self.project_settings(&task.project)?.gate_timeout();
        self.run_commands(
            task,
            CommandPurpose::Condition { step },
            commands,
            CommandTimeLimit::OfEachCommand(time_limit_of_a_command),
        )
    }

    pub(super) fn count_tests(
        &mut self,
        task: &TaskAddress,
        command: String,
    ) -> Result<(), DaemonError> {
        let time_limit = self.project_settings(&task.project)?.gate_timeout();
        self.run_commands(
            task,
            CommandPurpose::TestCount,
            vec![command],
            CommandTimeLimit::OfEachCommand(time_limit),
        )
    }

    pub(super) fn run_gate(
        &mut self,
        task: &TaskAddress,
        attempt: u64,
        commands: Vec<String>,
    ) -> Result<(), DaemonError> {
        let time_limit_of_a_command = match self
            .run(task)?
            .state
            .current_step()
            .and_then(|step| step.gate_timeout_milliseconds)
        {
            Some(milliseconds) => Duration::from_millis(milliseconds),
            None => self.project_settings(&task.project)?.gate_timeout(),
        };
        self.run_commands(
            task,
            CommandPurpose::Gate { attempt },
            commands,
            CommandTimeLimit::OfEachCommand(time_limit_of_a_command),
        )
    }

    pub(super) fn run_quick_check(
        &mut self,
        task: &TaskAddress,
        turn: u64,
        commands: Vec<String>,
    ) -> Result<(), DaemonError> {
        let time_limit = self.project_settings(&task.project)?.quick_check_timeout();
        self.run_commands(
            task,
            CommandPurpose::QuickCheck { turn },
            commands,
            CommandTimeLimit::OfTheWholeList(time_limit),
        )
    }

    pub(super) fn save_stack_state(
        &mut self,
        task: &TaskAddress,
        number: u64,
    ) -> Result<(), DaemonError> {
        let project_settings = self.project_settings(&task.project)?;
        let Some(stack_state_commands) = project_settings.stack_state_commands() else {
            self.handle(
                task,
                TaskCommand::RecordStackSnapshotFinished { passed: false },
                None,
            )?;
            return Ok(());
        };
        self.run_commands(
            task,
            CommandPurpose::StackSnapshot { number },
            stack_state_commands.snapshot().to_vec(),
            CommandTimeLimit::OfTheWholeList(project_settings.copy_script_timeout()),
        )
    }

    pub(super) fn return_stack_state(
        &mut self,
        task: &TaskAddress,
        restore: u64,
        state: u64,
    ) -> Result<(), DaemonError> {
        let project_settings = self.project_settings(&task.project)?;
        let Some(stack_state_commands) = project_settings.stack_state_commands() else {
            self.handle(
                task,
                TaskCommand::RecordStackRestoreFinished { passed: false },
                None,
            )?;
            return Ok(());
        };
        self.run_commands(
            task,
            CommandPurpose::StackRestore { restore, state },
            stack_state_commands.restore().to_vec(),
            CommandTimeLimit::OfTheWholeList(project_settings.copy_script_timeout()),
        )
    }

    fn run_commands(
        &mut self,
        task: &TaskAddress,
        purpose: CommandPurpose,
        commands: Vec<String>,
        time_limit: CommandTimeLimit,
    ) -> Result<(), DaemonError> {
        let environment = self.environment_of_commands(&task.project)?;
        let launcher = self.launcher_of_commands(task);
        let project_directory = self.data_directory.project_directory(&task.project)?;
        let reports = self.reports.clone();
        self.last_command_list_serial += 1;
        let serial = self.last_command_list_serial;
        let run = self.run_mut(task)?;
        let commands_to_run = CommandsToRun {
            commands,
            directory: directory_of_the_copy(task, run)?,
            environment,
            time_limit,
            launcher,
            folder_to_fill: None,
        };
        let commands_to_run = match purpose {
            CommandPurpose::StackSnapshot { number } => commands_to_run
                .that_save_the_stack_in(project_directory.stack_state(task.task, number)),
            CommandPurpose::StackRestore { state, .. } => commands_to_run
                .that_return_the_stack_from(&project_directory.stack_state(task.task, state)),
            CommandPurpose::BaseGate
            | CommandPurpose::Condition { .. }
            | CommandPurpose::Gate { .. }
            | CommandPurpose::QuickCheck { .. }
            | CommandPurpose::TestCount => commands_to_run,
        };
        let (command_list, thread) = CommandListRun::start(
            task.clone(),
            serial,
            purpose,
            commands_to_run,
            run.last_command_list.take(),
            reports,
        );
        run.work = Some(Work::RunningCommands(command_list));
        run.last_command_list = Some(thread);
        Ok(())
    }

    pub(super) fn take_started_command(
        &mut self,
        task: &TaskAddress,
        command_list: u64,
        purpose: CommandPurpose,
        command: String,
        pid: u32,
        started_at: Option<Timestamp>,
    ) -> Result<(), DaemonError> {
        let command_started = match purpose.check() {
            Some(check) => EventKind::CheckCommandStarted {
                check,
                command,
                pid,
                started_at,
            },
            None => EventKind::GateStarted {
                command,
                pid,
                started_at,
            },
        };
        let occurrence = if self.run(task)?.runs_commands(command_list) {
            self.occurrence_of_task(task, command_started)?
        } else {
            occurrence_that_came_late(task, command_started)
        };
        self.record(&task.project, purpose.marked_on(occurrence), None)?;
        Ok(())
    }

    pub(super) fn take_finished_command(
        &mut self,
        task: &TaskAddress,
        command_list: u64,
        purpose: CommandPurpose,
        finished_command: FinishedCommand,
    ) -> Result<(), DaemonError> {
        let output = finished_command.output();
        let FinishedCommand {
            command,
            exit_code,
            timed_out,
            tests,
            duration_milliseconds,
            ..
        } = finished_command;
        if self.run(task)?.runs_commands(command_list) {
            let result = match purpose {
                CommandPurpose::BaseGate => TaskCommand::RecordBaseGateCommand {
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::Condition { .. } => TaskCommand::RecordConditionCommand {
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::StackSnapshot { .. } => TaskCommand::RecordStackSnapshotCommand {
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::StackRestore { .. } => TaskCommand::RecordStackRestoreCommand {
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::Gate { attempt } => TaskCommand::RecordGateCommand {
                    attempt,
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::QuickCheck { turn } => TaskCommand::RecordQuickCheckCommand {
                    turn,
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                },
                CommandPurpose::TestCount => TaskCommand::RecordTestCountCommand {
                    command,
                    exit_code,
                    timed_out,
                    duration_milliseconds,
                    tests,
                },
            };
            self.handle(task, result, Some(output.as_bytes()))?;
            return Ok(());
        }
        let result_of_a_stopped_list = match purpose.check() {
            Some(check) => EventKind::CheckCommandFinished {
                check,
                command,
                exit_code,
                timed_out,
                tests,
            },
            None => EventKind::GateCommandFinished {
                command,
                exit_code,
                timed_out,
            },
        };
        let command_of_a_stopped_list = Occurrence {
            duration_milliseconds: Some(duration_milliseconds),
            ..occurrence_that_came_late(task, result_of_a_stopped_list)
        };
        self.record(
            &task.project,
            purpose.marked_on(command_of_a_stopped_list),
            Some(output.as_bytes()).filter(|output| !output.is_empty()),
        )?;
        Ok(())
    }

    pub(super) fn take_finished_command_list(
        &mut self,
        task: &TaskAddress,
        command_list: u64,
        purpose: CommandPurpose,
        passed: bool,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        if run.runs_commands(command_list) {
            run.work = None;
            let result = match purpose {
                CommandPurpose::BaseGate => TaskCommand::RecordBaseGateFinished { passed },
                CommandPurpose::Condition { .. } => TaskCommand::RecordConditionFinished { passed },
                CommandPurpose::StackSnapshot { .. } => {
                    TaskCommand::RecordStackSnapshotFinished { passed }
                }
                CommandPurpose::StackRestore { .. } => {
                    TaskCommand::RecordStackRestoreFinished { passed }
                }
                CommandPurpose::Gate { attempt } => {
                    TaskCommand::RecordGateFinished { attempt, passed }
                }
                CommandPurpose::QuickCheck { turn } => {
                    TaskCommand::RecordQuickCheckFinished { turn, passed }
                }
                CommandPurpose::TestCount => TaskCommand::RecordTestCountFinished { passed },
            };
            self.handle(task, result, None)?;
            return Ok(());
        }
        let result_of_a_stopped_list = match purpose.check() {
            Some(check) => EventKind::CheckFinished { check, passed },
            None => EventKind::GateFinished { passed },
        };
        self.record(
            &task.project,
            purpose.marked_on(occurrence_that_came_late(task, result_of_a_stopped_list)),
            None,
        )?;
        Ok(())
    }
}

pub(super) fn occurrence_that_came_late(task: &TaskAddress, kind: EventKind) -> Occurrence {
    Occurrence {
        task: Some(task.task),
        ..Occurrence::new(Timestamp::now(), kind)
    }
}
