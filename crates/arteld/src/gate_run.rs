use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Instant;

use artel_agents::start_time_of_process;
use artel_proto::TaskAddress;
use rustix::process::{Pid, Signal, kill_process_group};
use tokio::sync::mpsc::UnboundedSender;

use crate::work_report::{WorkNews, WorkReport};

const OWN_PROCESS_GROUP: i32 = 0;

pub struct GateRun {
    serial: u64,
    attempt: u64,
    stop: Arc<GateStop>,
}

#[derive(Default)]
struct GateStop {
    requested: AtomicBool,
    group_of_the_running_command: Mutex<Option<Pid>>,
}

struct GateThread {
    task: TaskAddress,
    gate: u64,
    attempt: u64,
    directory: PathBuf,
    reports: UnboundedSender<WorkReport>,
    stop: Arc<GateStop>,
}

impl GateRun {
    pub fn start(
        task: TaskAddress,
        serial: u64,
        attempt: u64,
        directory: &Path,
        commands: Vec<String>,
        reports: UnboundedSender<WorkReport>,
    ) -> Self {
        let stop = Arc::new(GateStop::default());
        let gate_thread = GateThread {
            task,
            gate: serial,
            attempt,
            directory: directory.to_owned(),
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

impl GateStop {
    fn request(&self) {
        self.requested.store(true, Ordering::SeqCst);
        if let Some(group) = *self.running_group() {
            kill(group);
        }
    }

    fn is_requested(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    fn watch(&self, group: Pid) {
        let mut running_group = self.running_group();
        *running_group = Some(group);
        if self.is_requested() {
            kill(group);
        }
    }

    fn forget_the_group(&self) {
        *self.running_group() = None;
    }

    fn running_group(&self) -> std::sync::MutexGuard<'_, Option<Pid>> {
        self.group_of_the_running_command
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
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
        let (mut output_reader, output_writer) = io::pipe()?;
        let error_writer = output_writer.try_clone()?;
        let mut shell = Command::new("sh");
        shell
            .arg("-c")
            .arg(command)
            .current_dir(&self.directory)
            .process_group(OWN_PROCESS_GROUP)
            .stdin(Stdio::null())
            .stdout(output_writer)
            .stderr(error_writer);
        let mut running_command = shell.spawn()?;
        drop(shell);
        let pid = running_command.id();
        if let Some(group) = i32::try_from(pid).ok().and_then(Pid::from_raw) {
            self.stop.watch(group);
        }
        self.report(WorkNews::GateCommandStarted {
            gate: self.gate,
            attempt: self.attempt,
            command: command.to_owned(),
            pid,
            started_at: start_time_of_process(pid),
        });
        let mut output = Vec::new();
        let read = output_reader.read_to_end(&mut output);
        let exit_status = running_command.wait();
        self.stop.forget_the_group();
        read?;
        Ok((
            exit_status?.code(),
            String::from_utf8_lossy(&output).into_owned(),
        ))
    }

    fn report(&self, news: WorkNews) {
        let _daemon_may_be_stopping = self.reports.send(WorkReport {
            task: self.task.clone(),
            news,
        });
    }
}

fn kill(group: Pid) {
    let _already_gone_or_killed = kill_process_group(group, Signal::KILL);
}
