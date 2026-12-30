#![allow(dead_code)]

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::{SessionLeader, StartsASession};
use jiff::Timestamp;
use rustix::process::{Pid, Signal, kill_process_group};

use crate::daemon_stage::LONGEST_WAIT;
use crate::task_stage::TaskStage;

pub struct ShellInItsOwnSession {
    leader: SessionLeader,
    shell: Child,
}

impl ShellInItsOwnSession {
    pub fn running(stage: &TaskStage, arteld: &Path, script: &str) -> Self {
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(script)
            .env_clear()
            .env("HOME", stage.stage.home_directory())
            .env("PATH", stage.stage.path_with_the_programs())
            .env("ARTELD", arteld)
            .env("CONFIG", stage.stage.config_directory())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (leader, shell) = command.start_a_session().unwrap();
        Self { leader, shell }
    }

    pub fn pid(&self) -> u32 {
        self.leader.pid
    }

    pub fn start_time(&self) -> Timestamp {
        self.leader.started_at.unwrap()
    }

    pub fn has_ended(&mut self) -> bool {
        self.shell.try_wait().unwrap().is_some()
    }

    pub fn wait_for_its_end(&mut self) {
        let waiting_since = Instant::now();
        while !self.has_ended() {
            assert!(
                waiting_since.elapsed() < LONGEST_WAIT,
                "process {} keeps running",
                self.pid()
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for ShellInItsOwnSession {
    fn drop(&mut self) {
        let _the_group_may_have_ended =
            kill_process_group(Pid::from_child(&self.shell), Signal::KILL);
        self.shell.wait().unwrap();
    }
}
