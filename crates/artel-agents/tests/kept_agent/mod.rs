#![allow(dead_code)]

use std::fs;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::{Launcher, StartsASession, end_process_tree};
use artel_core::daemon_record::KeeperNotes;
use nix::unistd::getsid;
use rustix::process::{Pid, test_kill_process};
use tempfile::TempDir;

use crate::agent_stage::{ARGUMENTS_BEFORE_THE_NOTE, SCRIPTED_AGENT, arteld, task_of_the_stage};

const LONGEST_WAIT: Duration = Duration::from_secs(30);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(10);
const NOTES: &str = "keepers";

const LEAVE_DESCENDANTS: &str = "
sleep 600 > /dev/null 2>&1 &
echo $! > in-the-group.pid
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sleep 600 > /dev/null 2>&1 &
echo $! > in-its-own-session.pid
";

pub struct KeptAgent {
    directory: TempDir,
    pub keeper: Child,
}

pub struct LeftDescendants {
    pub in_the_group: Pid,
    pub in_its_own_session: Pid,
}

impl KeptAgent {
    pub fn started_by_shell(script: &str) -> Self {
        Self::started(script, leader_of_a_session)
    }

    pub fn that_left_descendants_and_then(script: &str) -> (Self, LeftDescendants) {
        Self::that_left_descendants(script, leader_of_a_session)
    }

    pub fn launched_and_left_descendants(launcher: &Launcher) -> (Self, LeftDescendants) {
        Self::that_left_descendants("exec sleep 600", |keeper| launcher.launch(keeper).unwrap())
    }

    fn started(script: &str, start_the_keeper: impl FnOnce(Command) -> Child) -> Self {
        let directory = TempDir::new().unwrap();
        fs::write(
            directory.path().join("leave-descendants.sh"),
            LEAVE_DESCENDANTS,
        )
        .unwrap();
        let mut command = Command::new(arteld());
        command
            .args(ARGUMENTS_BEFORE_THE_NOTE)
            .arg(directory.path().join(NOTES))
            .arg(task_of_the_stage().to_string())
            .arg(SCRIPTED_AGENT)
            .args(["sh", "-c", script])
            .current_dir(directory.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        Self {
            directory,
            keeper: start_the_keeper(command),
        }
    }

    fn that_left_descendants(
        script: &str,
        start_the_keeper: impl FnOnce(Command) -> Child,
    ) -> (Self, LeftDescendants) {
        let kept_agent = Self::started(
            &format!("sh leave-descendants.sh\necho $$ > agent.pid\n{script}"),
            start_the_keeper,
        );
        let descendants = LeftDescendants {
            in_the_group: kept_agent.pid_in("in-the-group.pid"),
            in_its_own_session: kept_agent.pid_in("in-its-own-session.pid"),
        };
        wait_until("the descendant to lead a session of its own", || {
            session_of(descendants.in_its_own_session) == Some(descendants.in_its_own_session)
        });
        (kept_agent, descendants)
    }

    pub fn notes(&self) -> KeeperNotes {
        KeeperNotes::in_directory(self.directory.path().join(NOTES))
    }

    pub fn pid_of_the_keeper(&self) -> Pid {
        Pid::from_child(&self.keeper)
    }

    pub fn pid_of_the_agent(&self) -> Pid {
        self.pid_in("agent.pid")
    }

    pub fn pid_in(&self, file: &str) -> Pid {
        let file = self.directory.path().join(file);
        wait_until(&format!("the pid in {}", file.display()), || {
            fs::read_to_string(&file).is_ok_and(|written| written.ends_with('\n'))
        });
        let pid = fs::read_to_string(file).unwrap().trim().parse().unwrap();
        Pid::from_raw(pid).unwrap()
    }

    pub fn text_of(&self, file: &str) -> String {
        fs::read_to_string(self.directory.path().join(file)).unwrap()
    }

    pub fn let_go(&self, awaited: &str) {
        fs::write(self.directory.path().join(awaited), "").unwrap();
    }

    pub fn exit_of_the_keeper(&mut self) -> ExitStatus {
        let waiting_since = Instant::now();
        loop {
            if let Some(exit) = self.keeper.try_wait().unwrap() {
                return exit;
            }
            assert!(
                waiting_since.elapsed() < LONGEST_WAIT,
                "the keeper goes on after the end of its agent"
            );
            thread::sleep(PAUSE_BETWEEN_LOOKS);
        }
    }
}

impl Drop for KeptAgent {
    fn drop(&mut self) {
        if matches!(self.keeper.try_wait(), Ok(None)) {
            end_process_tree(self.pid_of_the_keeper());
            let _its_exit_is_of_no_interest = self.keeper.wait();
        }
    }
}

impl LeftDescendants {
    pub fn are_alive(&self) -> bool {
        is_alive(self.in_the_group) && is_alive(self.in_its_own_session)
    }

    pub fn wait_for_the_end(&self) {
        wait_until("the descendant in the group of the agent to end", || {
            !is_alive(self.in_the_group)
        });
        wait_until("the descendant in a session of its own to end", || {
            !is_alive(self.in_its_own_session)
        });
    }
}

fn leader_of_a_session(command: Command) -> Child {
    let (_, leader) = command.start_a_session().unwrap();
    leader
}

pub fn is_alive(process: Pid) -> bool {
    test_kill_process(process).is_ok()
}

pub fn session_of(process: Pid) -> Option<Pid> {
    let session = getsid(Some(nix::unistd::Pid::from_raw(process.as_raw_pid()))).ok()?;
    Pid::from_raw(session.as_raw())
}

pub fn wait_until(awaited: &str, is_reached: impl Fn() -> bool) {
    let waiting_since = Instant::now();
    while !is_reached() {
        assert!(
            waiting_since.elapsed() < LONGEST_WAIT,
            "{awaited} did not happen"
        );
        thread::sleep(PAUSE_BETWEEN_LOOKS);
    }
}
