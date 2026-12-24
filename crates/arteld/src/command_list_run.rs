use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use artel_agents::start_time_of_process;
use artel_proto::TaskAddress;
use artel_worktree::CommandOutput;
use tokio::sync::mpsc::UnboundedSender;

use crate::command_purpose::CommandPurpose;
use crate::command_time_limit::CommandTimeLimit;
use crate::finished_command::FinishedCommand;
use crate::printed_test_count::printed_test_count;
use crate::shell_result::ShellResult;
use crate::shell_stop::ShellStop;
use crate::work_report::{WorkNews, WorkReport};

const OWN_PROCESS_GROUP: i32 = 0;

pub struct CommandListRun {
    serial: u64,
    purpose: CommandPurpose,
    stop: Arc<ShellStop>,
}

struct CommandListThread {
    task: TaskAddress,
    serial: u64,
    purpose: CommandPurpose,
    directory: PathBuf,
    time_limit: CommandTimeLimit,
    reports: UnboundedSender<WorkReport>,
    stop: Arc<ShellStop>,
}

impl CommandListRun {
    pub fn start(
        task: TaskAddress,
        serial: u64,
        purpose: CommandPurpose,
        directory: &Path,
        commands: Vec<String>,
        time_limit: CommandTimeLimit,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let stop = Arc::new(ShellStop::default());
        let command_list_thread = CommandListThread {
            task,
            serial,
            purpose,
            directory: directory.to_owned(),
            time_limit,
            reports,
            stop: Arc::clone(&stop),
        };
        thread::spawn(move || command_list_thread.run(&commands));
        Self {
            serial,
            purpose,
            stop,
        }
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn purpose(&self) -> CommandPurpose {
        self.purpose
    }
}

impl Drop for CommandListRun {
    fn drop(&mut self) {
        self.stop.request();
    }
}

impl CommandListThread {
    fn run(&self, commands: &[String]) {
        let started = Instant::now();
        let mut passed = true;
        for command in commands {
            if self.stop.is_requested() {
                return;
            }
            let finished_command = self.run_command(command, self.deadline(started));
            let is_green = match self.purpose {
                CommandPurpose::TestCount => finished_command.tests.is_some(),
                CommandPurpose::BaseGate
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. } => finished_command.exit_code == Some(0),
            };
            let timed_out = finished_command.timed_out;
            passed &= is_green;
            self.report(WorkNews::CommandFinished {
                command_list: self.serial,
                purpose: self.purpose,
                finished_command,
            });
            match self.purpose {
                CommandPurpose::Gate { .. } if !is_green => break,
                CommandPurpose::BaseGate
                | CommandPurpose::QuickCheck { .. }
                | CommandPurpose::TestCount
                    if self.stop.is_requested() =>
                {
                    return;
                }
                CommandPurpose::QuickCheck { .. } if timed_out => break,
                CommandPurpose::BaseGate
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. }
                | CommandPurpose::TestCount => {}
            }
        }
        self.report(WorkNews::CommandListFinished {
            command_list: self.serial,
            purpose: self.purpose,
            passed,
        });
    }

    fn deadline(&self, list_started: Instant) -> Option<Instant> {
        match self.time_limit {
            CommandTimeLimit::OfEachCommand(time_limit) => Instant::now().checked_add(time_limit),
            CommandTimeLimit::OfTheWholeList(time_limit) => list_started.checked_add(time_limit),
        }
    }

    fn run_command(&self, command: &str, deadline: Option<Instant>) -> FinishedCommand {
        let started = Instant::now();
        let ShellResult {
            exit_code,
            tests,
            output,
        } = self
            .run_through_shell(command, deadline)
            .unwrap_or_else(|failure| ShellResult {
                exit_code: None,
                tests: None,
                output: format!("the command could not run: {failure}\n"),
            });
        FinishedCommand {
            command: command.to_owned(),
            exit_code,
            timed_out: exit_code.is_none() && self.stop.time_is_up(),
            tests,
            duration_milliseconds: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output,
        }
    }

    fn run_through_shell(
        &self,
        command: &str,
        deadline: Option<Instant>,
    ) -> io::Result<ShellResult> {
        let output = CommandOutput::new()?;
        let separate_errors = match self.purpose {
            CommandPurpose::TestCount => Some(CommandOutput::new()?),
            CommandPurpose::BaseGate
            | CommandPurpose::Gate { .. }
            | CommandPurpose::QuickCheck { .. } => None,
        };
        let mut running_command = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.directory)
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(separate_errors.as_ref().unwrap_or(&output).writer()?)
            .spawn()?;
        let pid = running_command.id();
        self.stop.watch(pid, deadline);
        self.report(WorkNews::CommandStarted {
            command_list: self.serial,
            purpose: self.purpose,
            command: command.to_owned(),
            pid,
            started_at: start_time_of_process(pid),
        });
        let exit_status = running_command.wait();
        self.stop.forget_the_shell();
        let exit_code = exit_status?.code();
        let mut output = output.written_so_far()?;
        let tests = match &separate_errors {
            Some(_) if exit_code == Some(0) => printed_test_count(&output),
            _ => None,
        };
        if let Some(errors) = separate_errors {
            output.push_str(&errors.written_so_far()?);
        }
        Ok(ShellResult {
            exit_code,
            tests,
            output,
        })
    }

    fn report(&self, news: WorkNews) {
        let _daemon_may_be_stopping = self.reports.send(WorkReport {
            task: self.task.clone(),
            news,
        });
    }
}
