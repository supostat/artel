use std::sync::Arc;
use std::thread;
use std::time::Instant;

use artel_proto::TaskAddress;
use tokio::sync::mpsc::UnboundedSender;

use crate::command_purpose::CommandPurpose;
use crate::command_time_limit::CommandTimeLimit;
use crate::commands_to_run::CommandsToRun;
use crate::finished_command::FinishedCommand;
use crate::shell_command_run::ShellCommandRun;
use crate::shell_stop::ShellStop;
use crate::work_report::{WorkNews, WorkReport};

pub struct CommandListRun {
    serial: u64,
    purpose: CommandPurpose,
    stop: Arc<ShellStop>,
}

struct CommandListThread {
    task: TaskAddress,
    serial: u64,
    purpose: CommandPurpose,
    commands_to_run: CommandsToRun,
    reports: UnboundedSender<WorkReport>,
    stop: Arc<ShellStop>,
}

impl CommandListRun {
    pub fn start(
        task: TaskAddress,
        serial: u64,
        purpose: CommandPurpose,
        commands_to_run: CommandsToRun,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let stop = Arc::new(ShellStop::default());
        let command_list_thread = CommandListThread {
            task,
            serial,
            purpose: purpose.clone(),
            commands_to_run,
            reports,
            stop: Arc::clone(&stop),
        };
        thread::spawn(move || command_list_thread.run());
        Self {
            serial,
            purpose,
            stop,
        }
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn purpose(&self) -> &CommandPurpose {
        &self.purpose
    }
}

impl Drop for CommandListRun {
    fn drop(&mut self) {
        self.stop.request();
    }
}

impl CommandListThread {
    fn run(&self) {
        let started = Instant::now();
        let mut passed = true;
        for command in &self.commands_to_run.commands {
            if self.stop.is_requested() {
                return;
            }
            let finished_command = self.run_command(command, self.deadline(started));
            let is_green = match self.purpose {
                CommandPurpose::TestCount => finished_command.tests.is_some(),
                CommandPurpose::BaseGate
                | CommandPurpose::Condition { .. }
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. } => finished_command.exit_code == Some(0),
            };
            let timed_out = finished_command.timed_out;
            passed &= is_green;
            self.report(WorkNews::CommandFinished {
                command_list: self.serial,
                purpose: self.purpose.clone(),
                finished_command,
            });
            match self.purpose {
                CommandPurpose::Condition { .. } | CommandPurpose::Gate { .. } if !is_green => {
                    break;
                }
                CommandPurpose::BaseGate
                | CommandPurpose::QuickCheck { .. }
                | CommandPurpose::TestCount
                    if self.stop.is_requested() =>
                {
                    return;
                }
                CommandPurpose::QuickCheck { .. } if timed_out => break,
                CommandPurpose::BaseGate
                | CommandPurpose::Condition { .. }
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. }
                | CommandPurpose::TestCount => {}
            }
        }
        self.report(WorkNews::CommandListFinished {
            command_list: self.serial,
            purpose: self.purpose.clone(),
            passed,
        });
    }

    fn deadline(&self, list_started: Instant) -> Option<Instant> {
        match self.commands_to_run.time_limit {
            CommandTimeLimit::OfEachCommand(time_limit) => Instant::now().checked_add(time_limit),
            CommandTimeLimit::OfTheWholeList(time_limit) => list_started.checked_add(time_limit),
        }
    }

    fn run_command(&self, command: &str, deadline: Option<Instant>) -> FinishedCommand {
        let shell_command_run = ShellCommandRun {
            command,
            directory: &self.commands_to_run.directory,
            environment: &self.commands_to_run.environment,
            deadline,
            prints_the_test_count: self.purpose == CommandPurpose::TestCount,
            stop: &self.stop,
            launcher: &self.commands_to_run.launcher,
        };
        shell_command_run.run(|pid, started_at| {
            self.report(WorkNews::CommandStarted {
                command_list: self.serial,
                purpose: self.purpose.clone(),
                command: command.to_owned(),
                pid,
                started_at,
            });
        })
    }

    fn report(&self, news: WorkNews) {
        let _daemon_may_be_stopping = self.reports.send(WorkReport {
            task: self.task.clone(),
            news,
        });
    }
}
