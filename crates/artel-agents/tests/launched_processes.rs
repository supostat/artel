mod agent_stage;
mod kept_agent;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use agent_stage::{
    AgentStage, NICENESS_NO_PROCESS_REACHES, SCRIPTED_AGENT, pid_of_the_agent_kept_by,
    pid_of_the_keeper, task_of_the_stage,
};
use artel_agents::{
    LaunchOwner, LaunchedProcesses, ProcessOrigin, SessionLeader, StartsASession,
    start_time_of_process,
};
use artel_proto::VARIABLE_WITH_THE_NAME_OF_THE_AGENT;
use jiff::SignedDuration;
use kept_agent::{KeptAgent, is_alive};
use nix::unistd::{getpgid, getsid};
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, getpriority_process, kill_process, setpriority_process,
    waitid,
};
use tempfile::TempDir;

const LONGEST_WAIT: Duration = Duration::from_secs(30);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(10);
const TIME_FOR_AN_ANSWER_THAT_SHOULD_WAIT: Duration = Duration::from_millis(500);
const SHIFT_OF_THE_CLOCK: SignedDuration = SignedDuration::from_hours(1);

const CHILD_AND_GRANDCHILD_IN_A_SESSION_OF_THEIR_OWN: &str = "
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c '
  sleep 600 &
  echo $! > grandchild.pid
  echo $$ > child.pid
  wait
' &
wait
";

const ORPHAN_IN_THE_GROUP_OF_ITS_PARENT: &str = "
sleep 600 > /dev/null 2>&1 &
echo $! > orphan.pid
";

const ORPHAN_IN_A_GROUP_OF_ITS_OWN: &str = "
set -m
sleep 600 > /dev/null 2>&1 &
echo $! > orphan.pid
";

const STRANGER_THAT_LEADS_A_SESSION: &str = "
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sleep 600 > /dev/null 2>&1 &
echo $! > stranger.pid
";

const STRANGER_IN_THE_SESSION_OF_THE_TEST: &str = "
sleep 600 > /dev/null 2>&1 &
echo $! > stranger.pid
";

const STRANGER_THAT_LEADS_A_SESSION_LATER: &str = "
perl -MPOSIX -e '
  select(undef, undef, undef, 0.01) until -e \"lead-a-session\";
  POSIX::setsid();
  exec @ARGV
' sleep 600 > /dev/null 2>&1 &
echo $! > stranger.pid
";

const STRANGER_BESIDE_THE_LEADER_OF_ITS_SESSION: &str = "
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c '
  echo $$ > leader.pid
  sleep 600 &
  echo $! > stranger.pid
  wait
' > /dev/null 2>&1 &
";

const STRANGER_FROM_A_SERVER_THAT_HAS_OUTLIVED_ITS_LEADER: &str = "
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c '
  (
    perl -MPOSIX -e \"POSIX::setsid(); exec @ARGV\" sleep 600 &
    echo $! > stranger.pid
    wait
  ) &
  echo $! > server.pid
' > /dev/null 2>&1 &
";

const STRANGER_BESIDE_AN_ENDED_PARENT: &str = "
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c '
  echo $$ > leader.pid
  (sleep 600 & echo $! > stranger.pid)
  exec sleep 600
' > /dev/null 2>&1 &
";

struct ProcessesOfTheTest {
    launched_processes: LaunchedProcesses,
    directory: TempDir,
}

struct RunningCommand {
    child: Child,
}

struct RunningProcess {
    leader: SessionLeader,
}

struct CommandThatWaitsForAnAnswer {
    command: Command,
    pid_to_ask_about: mpsc::Sender<u32>,
    answer: mpsc::Receiver<ProcessOrigin>,
}

impl RunningCommand {
    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for RunningCommand {
    fn drop(&mut self) {
        let _it_may_have_ended = self.child.kill();
        let _its_exit_is_of_no_interest = self.child.wait();
    }
}

impl StartsASession for RunningProcess {
    type Child = ();

    fn start_a_session(self) -> io::Result<(SessionLeader, ())> {
        Ok((self.leader, ()))
    }
}

impl StartsASession for CommandThatWaitsForAnAnswer {
    type Child = (RunningCommand, Option<ProcessOrigin>);

    fn start_a_session(self) -> io::Result<(SessionLeader, Self::Child)> {
        let (leader, child) = self.command.start_a_session()?;
        let command = RunningCommand { child };
        self.pid_to_ask_about.send(leader.pid).unwrap();
        let early_answer = self
            .answer
            .recv_timeout(TIME_FOR_AN_ANSWER_THAT_SHOULD_WAIT)
            .ok();
        Ok((leader, (command, early_answer)))
    }
}

impl ProcessesOfTheTest {
    fn new() -> Self {
        Self::beside_the_niceness_threshold(NICENESS_NO_PROCESS_REACHES)
    }

    fn beside_the_niceness_threshold(niceness_threshold: i32) -> Self {
        Self {
            launched_processes: LaunchedProcesses::with_the_niceness_threshold(niceness_threshold),
            directory: TempDir::new().unwrap(),
        }
    }

    fn shell(&self, program: &str, script: &str) -> Command {
        let mut shell = Command::new(program);
        shell
            .args(["-c", script])
            .current_dir(self.directory.path())
            .env_remove(VARIABLE_WITH_THE_NAME_OF_THE_AGENT)
            .stdin(Stdio::null());
        shell
    }

    fn launch(&self, owner: &LaunchOwner, program: &str, script: &str) -> RunningCommand {
        let child = self
            .launched_processes
            .launcher_for(owner.clone())
            .launch(self.shell(program, script))
            .unwrap();
        RunningCommand { child }
    }

    fn launch_to_the_end(&self, owner: &LaunchOwner, program: &str, script: &str) -> u32 {
        let mut leader = self.launch(owner, program, script);
        assert!(leader.child.wait().unwrap().success());
        leader.pid()
    }

    fn record(&self, owner: &LaunchOwner, leader: SessionLeader) {
        self.launched_processes
            .launcher_for(owner.clone())
            .launch(RunningProcess { leader })
            .unwrap();
    }

    fn stranger(&self, script: &str) -> u32 {
        assert!(self.shell("sh", script).status().unwrap().success());
        self.pid_in("stranger.pid")
    }

    fn pid_in(&self, file: &str) -> u32 {
        let file = self.file(file);
        wait_until("a process to write its pid", || {
            fs::read_to_string(&file).is_ok_and(|written| written.ends_with('\n'))
        });
        fs::read_to_string(&file).unwrap().trim().parse().unwrap()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }

    fn origin_of(&self, pid: u32) -> ProcessOrigin {
        self.launched_processes.origin_of(pid)
    }

    fn left_among(&self, pids: &[u32]) -> Vec<u32> {
        self.launched_processes
            .left_processes()
            .into_iter()
            .map(|process| process.pid)
            .filter(|pid| pids.contains(pid))
            .collect()
    }

    fn owners_at_work(&self) -> Vec<LaunchOwner> {
        self.launched_processes
            .owners_at_work_since_the_last_question()
            .into_iter()
            .collect()
    }

    fn nobody_worked(&self) -> bool {
        self.launched_processes
            .nobody_worked_since_the_last_question()
    }
}

impl Drop for ProcessesOfTheTest {
    fn drop(&mut self) {
        for entry in fs::read_dir(self.directory.path()).unwrap() {
            let file = entry.unwrap().path();
            if file.extension().is_some_and(|extension| extension == "pid")
                && let Ok(pid) = fs::read_to_string(file).unwrap().trim().parse()
            {
                let _it_may_have_ended = kill_process(process_id(pid), Signal::KILL);
            }
        }
    }
}

fn gate_of_a_task(task: u64) -> LaunchOwner {
    let mut address = task_of_the_stage();
    address.task = task;
    LaunchOwner::CommandOfTheTask { task: address }
}

fn agent_of_a_task(task: u64) -> LaunchOwner {
    let mut address = task_of_the_stage();
    address.task = task;
    LaunchOwner::AgentOfTheTask {
        task: address,
        agent: SCRIPTED_AGENT.to_owned(),
    }
}

fn process_id(pid: u32) -> Pid {
    Pid::from_raw(i32::try_from(pid).unwrap()).unwrap()
}

fn session_of(pid: u32) -> u32 {
    let session = getsid(Some(nix::unistd::Pid::from_raw(
        i32::try_from(pid).unwrap(),
    )));
    u32::try_from(session.unwrap().as_raw()).unwrap()
}

fn group_of(pid: u32) -> u32 {
    let group = getpgid(Some(nix::unistd::Pid::from_raw(
        i32::try_from(pid).unwrap(),
    )));
    u32::try_from(group.unwrap().as_raw()).unwrap()
}

fn leader_with_its_start(pid: u32) -> SessionLeader {
    SessionLeader {
        pid,
        started_at: Some(start_time_of_process(pid).unwrap()),
    }
}

fn leader_with_another_start(pid: u32) -> SessionLeader {
    SessionLeader {
        pid,
        started_at: Some(start_time_of_process(pid).unwrap() - SHIFT_OF_THE_CLOCK),
    }
}

fn wait_until(awaited: &str, is_reached: impl Fn() -> bool) {
    let waiting_since = Instant::now();
    while !is_reached() {
        assert!(
            waiting_since.elapsed() < LONGEST_WAIT,
            "{awaited} did not happen"
        );
        thread::sleep(PAUSE_BETWEEN_LOOKS);
    }
}

#[test]
fn launched_command_leads_a_session_and_a_group_of_its_own() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);

    let command = processes.launch(&owner, "sh", "exec sleep 600");

    assert_eq!(session_of(command.pid()), command.pid());
    assert_eq!(group_of(command.pid()), command.pid());
    assert_eq!(
        processes.origin_of(command.pid()),
        ProcessOrigin::Launched(owner)
    );
}

#[test]
fn descendants_in_a_session_of_their_own_belong_to_the_launch_of_their_ancestor() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    let _ancestor = processes.launch(&owner, "sh", CHILD_AND_GRANDCHILD_IN_A_SESSION_OF_THEIR_OWN);

    let child = processes.pid_in("child.pid");
    let grandchild = processes.pid_in("grandchild.pid");

    assert_eq!(session_of(child), child);
    assert_eq!(session_of(grandchild), child);
    for descendant in [child, grandchild] {
        assert_eq!(
            processes.origin_of(descendant),
            ProcessOrigin::Launched(owner.clone())
        );
    }
}

#[test]
fn orphan_in_the_group_of_an_ended_command_belongs_to_its_launch() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);

    let leader = processes.launch_to_the_end(&owner, "sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT);

    let orphan = processes.pid_in("orphan.pid");
    assert_eq!(group_of(orphan), leader);
    assert_eq!(processes.origin_of(orphan), ProcessOrigin::Launched(owner));
}

#[test]
fn orphan_in_another_group_of_the_session_belongs_to_its_launch() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);

    let leader = processes.launch_to_the_end(&owner, "bash", ORPHAN_IN_A_GROUP_OF_ITS_OWN);

    let orphan = processes.pid_in("orphan.pid");
    assert_eq!(group_of(orphan), orphan);
    assert_eq!(session_of(orphan), leader);
    assert_eq!(processes.origin_of(orphan), ProcessOrigin::Launched(owner));
}

#[test]
fn orphan_keeps_its_launch_while_other_commands_start_and_end() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    processes.launch_to_the_end(&owner, "sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT);

    for task in 2..5 {
        processes.launch_to_the_end(&gate_of_a_task(task), "sh", "true");
    }

    let orphan = processes.pid_in("orphan.pid");
    assert_eq!(processes.origin_of(orphan), ProcessOrigin::Launched(owner));
}

#[test]
fn descendants_left_by_two_agents_belong_each_to_the_agent_that_left_it() {
    let launched_processes =
        LaunchedProcesses::with_the_niceness_threshold(NICENESS_NO_PROCESS_REACHES);
    let agents = [1, 2].map(|task| {
        let owner = agent_of_a_task(task);
        let launcher = launched_processes.launcher_for(owner.clone());
        (owner, KeptAgent::launched_and_left_descendants(&launcher))
    });

    for (owner, (_running_agent, descendants)) in agents {
        for descendant in [descendants.in_the_group, descendants.in_its_own_session] {
            assert_eq!(
                launched_processes.origin_of(descendant.as_raw_pid().unsigned_abs()),
                ProcessOrigin::Launched(owner.clone())
            );
        }
    }
}

#[tokio::test]
async fn agent_its_keeper_and_its_command_belong_to_the_agent_of_the_task() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("command-without-the-name-of-the-agent");
    let mut session = stage.open(&agent, stage.setup()).await;
    session.prompt(1, "Run the command").unwrap();
    let command = pid_of_the_command_of(&stage).await;

    let its_agent = ProcessOrigin::Launched(LaunchOwner::AgentOfTheTask {
        task: task_of_the_stage(),
        agent: SCRIPTED_AGENT.to_owned(),
    });

    let keeper = pid_of_the_keeper(&session);
    for process in [keeper, pid_of_the_agent_kept_by(keeper), command] {
        assert_eq!(stage.launched_processes.origin_of(process), its_agent);
    }
}

#[tokio::test]
async fn variable_of_the_process_or_of_its_ancestor_names_the_agent_without_a_record() {
    let stage = AgentStage::new();
    let agent = stage.agent_playing("command-without-the-name-of-the-agent");
    let mut session = stage.open(&agent, stage.setup()).await;
    session.prompt(1, "Run the command").unwrap();
    let command = pid_of_the_command_of(&stage).await;

    let keeper = pid_of_the_keeper(&session);
    let own_niceness = getpriority_process(None).unwrap();
    for niceness_threshold in [NICENESS_NO_PROCESS_REACHES, own_niceness] {
        let without_records = LaunchedProcesses::with_the_niceness_threshold(niceness_threshold);
        for process in [keeper, pid_of_the_agent_kept_by(keeper), command] {
            assert_eq!(
                without_records.origin_of(process),
                ProcessOrigin::NamedAfterAnAgent {
                    agent: SCRIPTED_AGENT.to_owned()
                }
            );
        }
    }
}

async fn pid_of_the_command_of(stage: &AgentStage) -> u32 {
    let file = stage.copy().join("command.pid");
    let waiting_since = Instant::now();
    loop {
        if let Ok(written) = fs::read_to_string(&file)
            && written.ends_with('\n')
        {
            return written.trim().parse().unwrap();
        }
        assert!(
            waiting_since.elapsed() < LONGEST_WAIT,
            "the agent did not start its command"
        );
        tokio::time::sleep(PAUSE_BETWEEN_LOOKS).await;
    }
}

#[test]
fn process_started_past_the_registry_is_known_only_as_started_by_arteld() {
    let processes = ProcessesOfTheTest::new();
    let child = processes.shell("sh", "exec sleep 600").spawn().unwrap();
    let command = RunningCommand { child };

    assert_eq!(
        processes.origin_of(command.pid()),
        ProcessOrigin::StartedByArteld
    );
    assert_eq!(
        processes.origin_of(std::process::id()),
        ProcessOrigin::StartedByArteld
    );
}

#[test]
fn stranger_stays_outside_artel_beside_a_running_launch() {
    let processes = ProcessesOfTheTest::new();
    let _running_launch = processes.launch(&gate_of_a_task(1), "sh", "exec sleep 600");

    let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION);

    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
}

#[test]
fn stranger_as_nice_as_the_threshold_is_not_outside_artel() {
    let own_niceness = getpriority_process(None).unwrap();

    for (niceness_threshold, origin) in [
        (own_niceness + 1, ProcessOrigin::OutsideArtel),
        (own_niceness, ProcessOrigin::RunsWithLoweredPriority),
        (own_niceness - 1, ProcessOrigin::RunsWithLoweredPriority),
    ] {
        let processes = ProcessesOfTheTest::beside_the_niceness_threshold(niceness_threshold);
        let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION);
        wait_until("the stranger to lead its session", || {
            session_of(stranger) == stranger
        });

        assert_eq!(processes.origin_of(stranger), origin);
    }
}

#[test]
fn lowered_priority_tells_only_about_a_process_nothing_else_tells_about() {
    let processes =
        ProcessesOfTheTest::beside_the_niceness_threshold(getpriority_process(None).unwrap());
    let owner = gate_of_a_task(1);
    let launched = processes.launch(&owner, "sh", "exec sleep 600");
    let started_past_the_registry = RunningCommand {
        child: processes.shell("sh", "exec sleep 600").spawn().unwrap(),
    };
    let (_, mut leader) = processes
        .shell("sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT)
        .start_a_session()
        .unwrap();
    leader.wait().unwrap();

    for (process, origin) in [
        (launched.pid(), ProcessOrigin::Launched(owner)),
        (
            started_past_the_registry.pid(),
            ProcessOrigin::StartedByArteld,
        ),
        (
            processes.pid_in("orphan.pid"),
            ProcessOrigin::OutlivedTheLeaderOfItsSession,
        ),
    ] {
        assert_eq!(processes.origin_of(process), origin);
    }
}

#[test]
fn only_a_process_as_nice_as_the_threshold_that_leads_its_session_is_left() {
    let own_niceness = getpriority_process(None).unwrap();

    for (niceness_threshold, is_left) in [
        (own_niceness + 1, false),
        (own_niceness, true),
        (own_niceness - 1, true),
    ] {
        let processes = ProcessesOfTheTest::beside_the_niceness_threshold(niceness_threshold);
        let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION);
        wait_until("the stranger to lead its session", || {
            session_of(stranger) == stranger
        });
        assert!(processes.left_among(&[stranger]).is_empty());

        processes.launched_processes.go_on_after_an_earlier_daemon();

        let expected = if is_left { vec![stranger] } else { Vec::new() };
        assert_eq!(processes.left_among(&[stranger]), expected);
    }
}

#[test]
fn orphan_beside_a_living_leader_of_its_session_is_left_only_when_the_leader_is_as_nice() {
    let own_niceness = getpriority_process(None).unwrap();
    let processes = ProcessesOfTheTest::beside_the_niceness_threshold(own_niceness + 1);
    processes.launched_processes.go_on_after_an_earlier_daemon();
    let stranger = processes.stranger(STRANGER_BESIDE_AN_ENDED_PARENT);
    let leader = processes.pid_in("leader.pid");
    assert_eq!(session_of(stranger), leader);
    let both = [stranger, leader];

    setpriority_process(Some(process_id(stranger)), own_niceness + 1).unwrap();
    assert!(processes.left_among(&both).is_empty());

    setpriority_process(Some(process_id(leader)), own_niceness + 1).unwrap();
    let mut left = processes.left_among(&both);
    left.sort_unstable();
    let mut expected = both;
    expected.sort_unstable();
    assert_eq!(left, expected);
}

#[test]
fn orphan_that_outlived_the_leader_of_its_session_is_left_only_when_it_is_as_nice() {
    let own_niceness = getpriority_process(None).unwrap();
    let processes = ProcessesOfTheTest::beside_the_niceness_threshold(own_niceness + 1);
    processes.launched_processes.go_on_after_an_earlier_daemon();
    let (_, mut leader) = processes
        .shell("sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT)
        .start_a_session()
        .unwrap();
    leader.wait().unwrap();
    let orphan = processes.pid_in("orphan.pid");
    assert!(processes.left_among(&[orphan]).is_empty());

    setpriority_process(Some(process_id(orphan)), own_niceness + 1).unwrap();

    assert_eq!(processes.left_among(&[orphan]), [orphan]);
}

#[test]
fn orphan_in_the_session_arteld_itself_was_started_in_is_not_left() {
    let processes =
        ProcessesOfTheTest::beside_the_niceness_threshold(getpriority_process(None).unwrap());
    processes.launched_processes.go_on_after_an_earlier_daemon();

    let stranger = processes.stranger(STRANGER_IN_THE_SESSION_OF_THE_TEST);

    assert_eq!(session_of(stranger), session_of(std::process::id()));
    assert!(processes.left_among(&[stranger]).is_empty());
}

#[test]
fn process_of_a_launch_is_left_only_when_the_launch_is_unknown() {
    let own_niceness = getpriority_process(None).unwrap();
    let processes = ProcessesOfTheTest::beside_the_niceness_threshold(own_niceness);
    let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION);
    wait_until("the stranger to lead its session", || {
        session_of(stranger) == stranger
    });

    processes.launch_to_the_end(&gate_of_a_task(1), "sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT);
    let orphan = processes.pid_in("orphan.pid");
    let both = [stranger, orphan];

    assert_eq!(processes.left_among(&both), [stranger]);

    processes.record(&gate_of_a_task(2), leader_with_its_start(stranger));
    assert!(processes.left_among(&both).is_empty());

    let another_arteld = ProcessesOfTheTest::beside_the_niceness_threshold(own_niceness);
    another_arteld
        .launched_processes
        .go_on_after_an_earlier_daemon();
    let mut left = another_arteld.left_among(&both);
    left.sort_unstable();
    let mut expected = both;
    expected.sort_unstable();
    assert_eq!(left, expected);
}

#[test]
fn process_whose_parent_runs_is_not_left() {
    let processes =
        ProcessesOfTheTest::beside_the_niceness_threshold(getpriority_process(None).unwrap());
    processes.launched_processes.go_on_after_an_earlier_daemon();

    let stranger = processes.stranger(STRANGER_BESIDE_THE_LEADER_OF_ITS_SESSION);
    let leader = processes.pid_in("leader.pid");

    assert_eq!(processes.left_among(&[stranger, leader]), [leader]);
}

#[test]
fn orphan_of_an_unrecorded_session_has_outlived_its_leader_before_and_after_it_is_reaped() {
    let processes = ProcessesOfTheTest::new();
    let (leader, mut child) = processes
        .shell("sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT)
        .start_a_session()
        .unwrap();
    let orphan = processes.pid_in("orphan.pid");
    waitid(
        WaitId::Pid(process_id(leader.pid)),
        WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
    )
    .unwrap();
    assert_eq!(session_of(orphan), leader.pid);

    assert_eq!(
        processes.origin_of(orphan),
        ProcessOrigin::OutlivedTheLeaderOfItsSession
    );

    child.wait().unwrap();
    assert_eq!(
        processes.origin_of(orphan),
        ProcessOrigin::OutlivedTheLeaderOfItsSession
    );
}

#[test]
fn stranger_beside_the_running_leader_of_its_session_stays_outside_artel() {
    let processes = ProcessesOfTheTest::new();

    let stranger = processes.stranger(STRANGER_BESIDE_THE_LEADER_OF_ITS_SESSION);

    assert_eq!(session_of(stranger), processes.pid_in("leader.pid"));
    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
}

#[test]
fn stranger_with_its_own_session_stays_outside_artel_when_only_its_ancestor_outlived_a_leader() {
    let processes = ProcessesOfTheTest::new();

    let stranger = processes.stranger(STRANGER_FROM_A_SERVER_THAT_HAS_OUTLIVED_ITS_LEADER);

    let server = processes.pid_in("server.pid");
    wait_until("the leader of the server to end", || {
        !is_alive(process_id(session_of(server)))
    });
    wait_until("the stranger to lead its session", || {
        session_of(stranger) == stranger
    });
    assert_eq!(
        processes.origin_of(server),
        ProcessOrigin::OutlivedTheLeaderOfItsSession
    );
    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
}

#[test]
fn nearest_of_two_records_names_the_owner() {
    let processes = ProcessesOfTheTest::new();
    let outer = gate_of_a_task(1);
    let inner = gate_of_a_task(2);
    let command = processes.launch(&outer, "sh", CHILD_AND_GRANDCHILD_IN_A_SESSION_OF_THEIR_OWN);
    let grandchild = processes.pid_in("grandchild.pid");
    let child = processes.pid_in("child.pid");

    processes.record(&inner, leader_with_its_start(child));

    assert_eq!(
        processes.origin_of(grandchild),
        ProcessOrigin::Launched(inner)
    );
    assert_eq!(
        processes.origin_of(command.pid()),
        ProcessOrigin::Launched(outer)
    );
}

#[test]
fn record_of_a_session_without_processes_is_forgotten() {
    let processes = ProcessesOfTheTest::new();
    let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION_LATER);
    processes.record(&gate_of_a_task(1), leader_with_its_start(stranger));

    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
    fs::write(processes.file("lead-a-session"), "").unwrap();
    wait_until("the stranger to lead its session", || {
        session_of(stranger) == stranger
    });

    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
}

#[test]
fn pid_given_to_a_process_with_another_start_takes_the_record_away() {
    let processes = ProcessesOfTheTest::new();
    let stranger = processes.stranger(STRANGER_THAT_LEADS_A_SESSION);
    wait_until("the stranger to lead its session", || {
        session_of(stranger) == stranger
    });

    processes.record(&gate_of_a_task(1), leader_with_another_start(stranger));

    assert_eq!(processes.origin_of(stranger), ProcessOrigin::OutsideArtel);
}

#[test]
fn running_command_keeps_its_launch_when_the_clock_is_shifted() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    let command = processes.launch(&owner, "sh", "exec sleep 600");

    processes.record(&owner, leader_with_another_start(command.pid()));

    assert_eq!(
        processes.origin_of(command.pid()),
        ProcessOrigin::Launched(owner)
    );
}

#[test]
fn ended_process_is_unidentified_before_and_after_it_is_reaped() {
    let processes = ProcessesOfTheTest::new();
    let mut command = processes.launch(&gate_of_a_task(1), "sh", "exec sleep 600");
    let pid = command.pid();

    command.child.kill().unwrap();
    waitid(
        WaitId::Pid(process_id(pid)),
        WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
    )
    .unwrap();
    assert_eq!(processes.origin_of(pid), ProcessOrigin::Unidentified);

    command.child.wait().unwrap();
    assert_eq!(processes.origin_of(pid), ProcessOrigin::Unidentified);
}

#[test]
fn owner_is_at_work_while_its_command_runs_and_once_more_after_its_end() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    let mut command = processes.launch(&owner, "sh", "exec sleep 600");

    let while_it_runs = [processes.owners_at_work(), processes.owners_at_work()];
    command.child.kill().unwrap();
    command.child.wait().unwrap();
    let after_its_end = [processes.owners_at_work(), processes.owners_at_work()];

    assert_eq!(while_it_runs, [vec![owner.clone()], vec![owner.clone()]]);
    assert_eq!(after_its_end, [vec![owner], Vec::new()]);
}

#[test]
fn everyone_who_came_and_went_between_two_questions_was_at_work() {
    let processes = ProcessesOfTheTest::new();
    let owners = [agent_of_a_task(1), gate_of_a_task(1), gate_of_a_task(2)];
    for owner in &owners {
        processes.launch_to_the_end(owner, "sh", "true");
    }
    processes.launch_to_the_end(&owners[1], "sh", "true");

    let named = processes.owners_at_work();

    assert_eq!(
        named.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from(owners)
    );
    assert!(processes.owners_at_work().is_empty());
}

#[test]
fn owner_is_at_work_while_a_process_left_by_its_command_runs() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    processes.launch_to_the_end(&owner, "sh", ORPHAN_IN_THE_GROUP_OF_ITS_PARENT);
    let orphan = processes.pid_in("orphan.pid");

    let while_the_orphan_runs = [processes.owners_at_work(), processes.owners_at_work()];
    kill_process(process_id(orphan), Signal::KILL).unwrap();
    wait_until("the orphan to end", || !is_alive(process_id(orphan)));
    let after_its_end = [processes.owners_at_work(), processes.owners_at_work()];

    assert_eq!(
        while_the_orphan_runs,
        [vec![owner.clone()], vec![owner.clone()]]
    );
    assert_eq!(after_its_end, [vec![owner], Vec::new()]);
}

#[test]
fn nobody_worked_only_when_the_last_question_has_named_everyone() {
    let processes = ProcessesOfTheTest::new();
    let before_the_first_launch = processes.nobody_worked();
    processes.launch_to_the_end(&gate_of_a_task(1), "sh", "true");

    let after_a_command_nobody_has_asked_about = processes.nobody_worked();
    processes.owners_at_work();
    let after_the_question = processes.nobody_worked();

    assert!(before_the_first_launch);
    assert!(!after_a_command_nobody_has_asked_about);
    assert!(after_the_question);
}

#[test]
fn owners_are_named_in_words() {
    assert_eq!(
        [
            agent_of_a_task(1),
            gate_of_a_task(2),
            LaunchOwner::ReadinessCheckOfTheProject {
                project: "web".to_owned()
            },
        ]
        .map(|owner| owner.to_string()),
        [
            format!("agent `{SCRIPTED_AGENT}` of task demo/1"),
            "a command of the project in task demo/2".to_owned(),
            "the readiness check of project `web`".to_owned(),
        ]
    );
}

#[test]
fn question_about_a_command_waits_for_its_record() {
    let processes = ProcessesOfTheTest::new();
    let owner = gate_of_a_task(1);
    let (pid_to_ask_about, asked_pid) = mpsc::channel();
    let (answers, answer) = mpsc::channel();
    let asked_processes = processes.launched_processes.clone();
    let asking = thread::spawn(move || {
        let origin = asked_processes.origin_of(asked_pid.recv().unwrap());
        let _nobody_may_wait_for_it = answers.send(origin.clone());
        origin
    });

    let (_running_command, early_answer) = processes
        .launched_processes
        .launcher_for(owner.clone())
        .launch(CommandThatWaitsForAnAnswer {
            command: processes.shell("sh", "exec sleep 600"),
            pid_to_ask_about,
            answer,
        })
        .unwrap();

    assert_eq!(early_answer, None);
    assert_eq!(asking.join().unwrap(), ProcessOrigin::Launched(owner));
}
