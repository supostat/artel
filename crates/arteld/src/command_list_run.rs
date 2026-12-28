use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Instant;

use artel_proto::TaskAddress;
use tokio::sync::mpsc::UnboundedSender;

use crate::command_purpose::CommandPurpose;
use crate::command_time_limit::CommandTimeLimit;
use crate::commands_to_run::CommandsToRun;
use crate::empty_private_folder::make_an_empty_private_folder;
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
        earlier_list: Option<JoinHandle<()>>,
        reports: UnboundedSender<WorkReport>,
    ) -> (Self, JoinHandle<()>) {
        let stop = Arc::new(ShellStop::default());
        let command_list_thread = CommandListThread {
            task,
            serial,
            purpose: purpose.clone(),
            commands_to_run,
            reports,
            stop: Arc::clone(&stop),
        };
        let thread = thread::spawn(move || {
            wait_for_the_end_of(earlier_list);
            command_list_thread.run();
        });
        let run = Self {
            serial,
            purpose,
            stop,
        };
        (run, thread)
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

pub fn wait_for_the_end_of(command_list: Option<JoinHandle<()>>) {
    if let Some(command_list) = command_list {
        let _the_list_may_have_ended_in_a_panic = command_list.join();
    }
}

impl CommandListThread {
    fn run(&self) {
        if let Err(failure) = self.empty_the_folder_to_fill() {
            self.report_that_the_first_command_could_not_run(failure);
            self.report_the_end_of_the_list(false);
            return;
        }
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
                | CommandPurpose::StackSnapshot { .. }
                | CommandPurpose::StackRestore { .. }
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
                CommandPurpose::Condition { .. }
                | CommandPurpose::StackSnapshot { .. }
                | CommandPurpose::StackRestore { .. }
                | CommandPurpose::Gate { .. }
                    if !is_green =>
                {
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
                | CommandPurpose::StackSnapshot { .. }
                | CommandPurpose::StackRestore { .. }
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. }
                | CommandPurpose::TestCount => {}
            }
        }
        self.report_the_end_of_the_list(passed);
    }

    fn empty_the_folder_to_fill(&self) -> Result<(), String> {
        let Some(folder) = &self.commands_to_run.folder_to_fill else {
            return Ok(());
        };
        make_an_empty_private_folder(folder).map_err(|failure| {
            format!(
                "the folder {} for the state of the stack could not be made: {failure}\n",
                folder.display()
            )
        })
    }

    fn report_that_the_first_command_could_not_run(&self, failure: String) {
        let Some(command) = self.commands_to_run.commands.first() else {
            return;
        };
        self.report(WorkNews::CommandFinished {
            command_list: self.serial,
            purpose: self.purpose.clone(),
            finished_command: FinishedCommand {
                command: command.clone(),
                exit_code: None,
                timed_out: false,
                tests: None,
                duration_milliseconds: 0,
                printed: failure,
                hint: None,
            },
        });
    }

    fn report_the_end_of_the_list(&self, passed: bool) {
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
