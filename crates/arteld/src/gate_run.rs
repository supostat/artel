use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::start_time_of_process;
use artel_proto::TaskAddress;
use artel_worktree::CommandOutput;
use tokio::sync::mpsc::UnboundedSender;

use crate::shell_stop::ShellStop;
use crate::work_report::{WorkNews, WorkReport};

const OWN_PROCESS_GROUP: i32 = 0;

pub struct GateRun {
    serial: u64,
    attempt: u64,
    stop: Arc<ShellStop>,
}

struct GateThread {
    task: TaskAddress,
    gate: u64,
    attempt: u64,
    directory: PathBuf,
    time_limit_of_a_command: Duration,
    reports: UnboundedSender<WorkReport>,
    stop: Arc<ShellStop>,
}

impl GateRun {
    pub fn start(
        task: TaskAddress,
        serial: u64,
        attempt: u64,
        directory: &Path,
        commands: Vec<String>,
        time_limit_of_a_command: Duration,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let stop = Arc::new(ShellStop::default());
        let gate_thread = GateThread {
            task,
            gate: serial,
            attempt,
            directory: directory.to_owned(),
            time_limit_of_a_command,
            reports,
            stop: Arc::clone(&stop),
        };
        thread::spawn(move || gate_thread.run(&commands));
        Self {
            serial,
            attempt,
            stop,
        }
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    pub fn attempt(&self) -> u64 {
        self.attempt
    }
}

impl Drop for GateRun {
    fn drop(&mut self) {
        self.stop.request();
    }
}

impl GateThread {
    fn run(&self, commands: &[String]) {
        for command in commands {
            if self.stop.is_requested() {
                return;
            }
            let started = Instant::now();
            let (exit_code, output) = match self.run_through_shell(command) {
                Ok(finished) => finished,
                Err(failure) => (None, format!("the command could not run: {failure}\n")),
            };
            self.report(WorkNews::GateCommandFinished {
                gate: self.gate,
                attempt: self.attempt,
                command: command.clone(),
                exit_code,
                timed_out: exit_code.is_none() && self.stop.time_is_up(),
                duration_milliseconds: u64::try_from(started.elapsed().as_millis())
                    .unwrap_or(u64::MAX),
                output,
            });
            if exit_code != Some(0) {
                self.report(WorkNews::GateFinished {
                    gate: self.gate,
                    attempt: self.attempt,
                    passed: false,
                });
                return;
            }
        }
        self.report(WorkNews::GateFinished {
            gate: self.gate,
            attempt: self.attempt,
            passed: true,
        });
    }

    fn run_through_shell(&self, command: &str) -> io::Result<(Option<i32>, String)> {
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
        self.stop.watch(
            pid,
            Instant::now().checked_add(self.time_limit_of_a_command),
        );
        self.report(WorkNews::GateCommandStarted {
            gate: self.gate,
            attempt: self.attempt,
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
