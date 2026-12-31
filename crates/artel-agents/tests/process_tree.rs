mod agent_stage;
mod kept_agent;

use std::fs::{self, File};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::thread;
use std::time::Duration;

use artel_agents::{
    LeftProcess, StartsASession, end_process_tree, end_the_processes_with_their_descendants,
    end_those_left_in_the_session, start_time_of_process,
};
use jiff::{SignedDuration, Timestamp};
use kept_agent::{KeptAgent, is_alive, session_of, wait_until};
use rustix::process::{Pid, WaitId, WaitIdOptions, getpriority_process, waitid};
use tempfile::TempDir;

const SHELLS_UNDER_THE_FIRST_ONE: usize = 20;
const PROCESSES_UNDER_ONE_SHELL: usize = 3;
const TREES_THAT_SHOW_A_RARE_SLIP: usize = 10;
const LONG_ENOUGH_FOR_A_KILLED_PROCESS_TO_END: Duration = Duration::from_millis(300);

const FIRST_SHELL: &str = "
set -m
for shell in $(seq 1 $1); do
  bash shell_with_a_command.sh &
done
wait
";

const SHELL_WITH_A_COMMAND: &str = "
trap 'echo $$ >> woken_processes' HUP
set -m
bash command.sh &
wait
";

const COMMAND: &str = "
trap 'echo $$ >> woken_processes' HUP
sleep 300 &
echo $PPID $$ $! >> started_processes
wait
";

const LEADER_THAT_LEAVES_A_GROUP_IN_ITS_SESSION: &str = "
set -m
sleep 600 > /dev/null 2>&1 &
echo $! > left.pid
";

struct SessionLeftByItsLeader {
    leader: Child,
    leader_started_at: Timestamp,
    left: Pid,
}

impl SessionLeftByItsLeader {
    fn create() -> Self {
        let directory = TempDir::new().unwrap();
        let mut command = Command::new("bash");
        command
            .args(["-c", LEADER_THAT_LEAVES_A_GROUP_IN_ITS_SESSION])
            .current_dir(directory.path());
        let leader = leader_of_a_session(command);
        let leader_started_at = start_time_of_process(leader.id()).unwrap();
        wait_until("the end of the leader", || {
            has_ended_unreaped(process_id(leader.id()))
        });
        let left = fs::read_to_string(directory.path().join("left.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        Self {
            leader,
            leader_started_at,
            left: process_id(left),
        }
    }

    fn pid_of_the_leader(&self) -> Pid {
        process_id(self.leader.id())
    }

    fn end_those_left_from(&self, niceness_threshold: i32) {
        end_those_left_in_the_session(self.leader.id(), self.leader_started_at, niceness_threshold);
    }

    fn has_nobody_left(&self) -> bool {
        !is_alive(self.left)
    }
}

impl Drop for SessionLeftByItsLeader {
    fn drop(&mut self) {
        end_process_tree(self.pid_of_the_leader());
        let _its_exit_is_of_no_interest = self.leader.wait();
    }
}

struct TreeOfShells {
    directory: TempDir,
    first_shell: Child,
}

impl TreeOfShells {
    fn with_every_shell_and_command_in_a_group_of_its_own(
        start_the_first_shell: impl Fn(Command) -> Child,
    ) -> Self {
        let directory = TempDir::new().unwrap();
        for (file, script) in [
            ("first_shell.sh", FIRST_SHELL),
            ("shell_with_a_command.sh", SHELL_WITH_A_COMMAND),
            ("command.sh", COMMAND),
        ] {
            fs::write(directory.path().join(file), script).unwrap();
        }
        let output = File::create(directory.path().join("output")).unwrap();
        let mut first_shell = Command::new("bash");
        first_shell
            .arg("first_shell.sh")
            .arg(SHELLS_UNDER_THE_FIRST_ONE.to_string())
            .current_dir(directory.path())
            .stdout(output.try_clone().unwrap())
            .stderr(output);
        let tree = Self {
            directory,
            first_shell: start_the_first_shell(first_shell),
        };
        wait_until("every shell to start its command", || {
            tree.started_processes().len() == SHELLS_UNDER_THE_FIRST_ONE * PROCESSES_UNDER_ONE_SHELL
        });
        tree
    }

    fn end(&mut self) {
        end_process_tree(process_id(self.first_shell.id()));
        self.first_shell.wait().unwrap();
        wait_until("every process of the tree to end", || {
            self.started_processes()
                .into_iter()
                .all(|process| !is_alive(process))
        });
    }

    fn started_processes(&self) -> Vec<Pid> {
        self.text_of("started_processes")
            .split_whitespace()
            .map(|process| process_id(process.parse().unwrap()))
            .collect()
    }

    fn text_of(&self, file: &str) -> String {
        fs::read_to_string(self.file(file)).unwrap_or_default()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }
}

fn leader_of_a_session(command: Command) -> Child {
    let (_, leader) = command.start_a_session().unwrap();
    leader
}

fn leader_of_a_group(mut command: Command) -> Child {
    command.process_group(0).spawn().unwrap()
}

fn sleep_for_long() -> Command {
    let mut sleep = Command::new("sleep");
    sleep.arg("600");
    sleep
}

fn left_process(pid: u32) -> LeftProcess {
    LeftProcess {
        pid,
        name: "shown".to_owned(),
        started_at: start_time_of_process(pid).unwrap(),
    }
}

fn process_id(number: u32) -> Pid {
    Pid::from_raw(i32::try_from(number).unwrap()).unwrap()
}

fn has_ended_unreaped(process: Pid) -> bool {
    let look_without_reaping =
        WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    waitid(WaitId::Pid(process), look_without_reaping)
        .unwrap()
        .is_some()
}

#[test]
fn no_shell_sees_its_command_stop_and_writes_about_it() {
    for _ in 0..TREES_THAT_SHOW_A_RARE_SLIP {
        let mut tree =
            TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own(leader_of_a_session);

        tree.end();

        assert_eq!(tree.text_of("output"), "");
    }
}

#[test]
fn no_stopped_process_is_woken_by_the_end_of_its_parent() {
    for _ in 0..TREES_THAT_SHOW_A_RARE_SLIP {
        let mut tree =
            TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own(leader_of_a_session);

        tree.end();

        assert_eq!(tree.text_of("woken_processes"), "");
    }
}

#[test]
fn descendant_in_a_session_of_its_own_ends_with_the_keeper_of_its_agent() {
    let (mut kept_agent, descendants) = KeptAgent::that_left_descendants_and_then("exec sleep 600");
    let agent = kept_agent.pid_of_the_agent();
    assert!(descendants.are_alive());

    end_process_tree(kept_agent.pid_of_the_keeper());

    kept_agent.keeper.wait().unwrap();
    wait_until("the agent to end", || !is_alive(agent));
    descendants.wait_for_the_end();
}

#[test]
fn process_of_a_session_whose_leader_has_ended_ends_with_the_tree() {
    let session = SessionLeftByItsLeader::create();
    assert_eq!(session_of(session.left), Some(session.pid_of_the_leader()));

    end_process_tree(session.pid_of_the_leader());

    wait_until("the process that the leader left to end", || {
        session.has_nobody_left()
    });
}

#[test]
fn only_marked_processes_of_the_session_of_an_ended_leader_are_ended() {
    let session = SessionLeftByItsLeader::create();
    let niceness = getpriority_process(Some(session.left)).unwrap();

    session.end_those_left_from(niceness + 1);
    thread::sleep(LONG_ENOUGH_FOR_A_KILLED_PROCESS_TO_END);
    let unmarked_process_has_ended = session.has_nobody_left();
    session.end_those_left_from(niceness);

    assert!(!unmarked_process_has_ended);
    wait_until("the marked process to end", || session.has_nobody_left());
}

#[test]
fn session_of_another_leader_under_the_same_number_is_left_alone() {
    let mut leader = leader_of_a_session(sleep_for_long());
    let started_at = start_time_of_process(leader.id()).unwrap();
    let niceness = getpriority_process(Some(process_id(leader.id()))).unwrap();
    let start_of_the_earlier_leader = started_at - SignedDuration::from_secs(1);

    end_those_left_in_the_session(leader.id(), start_of_the_earlier_leader, niceness);
    thread::sleep(LONG_ENOUGH_FOR_A_KILLED_PROCESS_TO_END);
    let end_for_the_sake_of_the_earlier_leader = leader.try_wait().unwrap();
    end_those_left_in_the_session(leader.id(), started_at, niceness);

    leader.wait().unwrap();
    assert_eq!(end_for_the_sake_of_the_earlier_leader, None);
}

#[test]
fn shown_process_ends_with_all_its_descendants_and_every_one_is_named() {
    let mut tree =
        TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own(leader_of_a_session);
    let first_shell = tree.first_shell.id();
    let mut stranger = leader_of_a_session(sleep_for_long());
    let mut expected: Vec<Pid> = tree.started_processes();
    expected.push(process_id(first_shell));

    let ended = end_the_processes_with_their_descendants(&[left_process(first_shell)]);

    tree.first_shell.wait().unwrap();
    for process in expected {
        assert!(ended.contains(&process.as_raw_pid().unsigned_abs()));
        wait_until("a process of the tree to end", || !is_alive(process));
    }
    assert!(!ended.contains(&stranger.id()));
    let end_of_the_stranger = stranger.try_wait().unwrap();
    end_process_tree(process_id(stranger.id()));
    stranger.wait().unwrap();
    assert_eq!(end_of_the_stranger, None);
}

#[test]
fn pid_given_to_another_process_since_it_was_shown_is_left_alone() {
    let mut process = leader_of_a_session(sleep_for_long());
    let shown = left_process(process.id());
    let shown_before_the_pid_was_given_again = LeftProcess {
        started_at: shown.started_at - SignedDuration::from_secs(1),
        ..shown.clone()
    };

    let ended_first =
        end_the_processes_with_their_descendants(&[shown_before_the_pid_was_given_again]);
    thread::sleep(LONG_ENOUGH_FOR_A_KILLED_PROCESS_TO_END);
    let end_for_the_sake_of_the_earlier_one = process.try_wait().unwrap();
    let ended_then = end_the_processes_with_their_descendants(&[shown]);

    process.wait().unwrap();
    assert!(ended_first.is_empty(), "{ended_first:?}");
    assert_eq!(end_for_the_sake_of_the_earlier_one, None);
    assert_eq!(ended_then, [process.id()]);
}

#[test]
fn process_in_the_session_that_the_first_shell_does_not_lead_lives_on() {
    let mut stranger = leader_of_a_group(sleep_for_long());
    let mut tree =
        TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own(leader_of_a_group);
    assert_eq!(
        session_of(process_id(stranger.id())),
        session_of(process_id(tree.first_shell.id()))
    );

    tree.end();

    let has_ended = stranger.try_wait().unwrap();
    stranger.kill().unwrap();
    stranger.wait().unwrap();
    assert_eq!(has_ended, None);
}
