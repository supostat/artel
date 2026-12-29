#![allow(dead_code)]

use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::{StartsASession, start_time_of_process};
use jiff::Timestamp;

use crate::daemon_stage::LONGEST_WAIT;

const OWN_PROCESS_GROUP: i32 = 0;

pub struct LongProcess {
    process: Child,
}

impl LongProcess {
    pub fn started_in_its_own_group() -> Self {
        let mut command = long_command();
        command.process_group(OWN_PROCESS_GROUP);
        Self {
            process: command.spawn().unwrap(),
        }
    }

    pub fn started_in_its_own_session() -> Self {
        let (_, process) = long_command().start_a_session().unwrap();
        Self { process }
    }

    pub fn pid(&self) -> u32 {
        self.process.id()
    }

    pub fn start_time(&self) -> Timestamp {
        start_time_of_process(self.pid()).expect("the process runs")
    }

    pub fn has_ended(&mut self) -> bool {
        self.process.try_wait().unwrap().is_some()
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

impl Drop for LongProcess {
    fn drop(&mut self) {
        if !self.has_ended() {
            self.process.kill().unwrap();
            self.process.wait().unwrap();
        }
    }
}

fn long_command() -> Command {
    let mut command = Command::new("sleep");
    command.arg("600").stdin(Stdio::null());
    command
}
