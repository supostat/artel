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
            let is_green = finished_command.exit_code == Some(0);
            let timed_out = finished_command.timed_out;
            passed &= is_green;
            self.report(WorkNews::CommandFinished {
                command_list: self.serial,
                purpose: self.purpose,
                finished_command,
            });
            match self.purpose {
                CommandPurpose::Gate { .. } if !is_green => break,
                CommandPurpose::BaseGate | CommandPurpose::QuickCheck { .. }
                    if self.stop.is_requested() =>
                {
                    return;
                }
                CommandPurpose::QuickCheck { .. } if timed_out => break,
                CommandPurpose::BaseGate
                | CommandPurpose::Gate { .. }
                | CommandPurpose::QuickCheck { .. } => {}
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
        let (exit_code, output) = match self.run_through_shell(command, deadline) {
            Ok(finished) => finished,
            Err(failure) => (None, format!("the command could not run: {failure}\n")),
        };
        FinishedCommand {
            command: command.to_owned(),
            exit_code,
            timed_out: exit_code.is_none() && self.stop.time_is_up(),
            duration_milliseconds: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output,
        }
    }

    fn run_through_shell(
        &self,
        command: &str,
        deadline: Option<Instant>,
    ) -> io::Result<(Option<i32>, String)> {
        let output = CommandOutput::new()?;
        let mut running_command = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.directory)
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output.writer()?)
            .stderr(output.writer()?)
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
        Ok((exit_status?.code(), output.written_so_far()?))
    }

    fn report(&self, news: WorkNews) {
        let _daemon_may_be_stopping = self.reports.send(WorkReport {
            task: self.task.clone(),
            news,
        });
    }
}
