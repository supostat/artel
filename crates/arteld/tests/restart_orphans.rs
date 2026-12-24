mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::start_time_of_process;
use artel_core::data_directory::DataDirectory;
use artel_core::journal::Journal;
use artel_proto::{EventKind, Occurrence};
use daemon_stage::LONGEST_WAIT;
use jiff::{SignedDuration, Timestamp};
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{PROJECT, TaskStage, events_named, names_of, process_is_alive, wait_until};

const OWN_PROCESS_GROUP: i32 = 0;
const COMMAND_OF_A_LONG_PROCESS: &str = "sleep 600";

struct LongProcess {
    process: Child,
}

impl LongProcess {
    fn started_in_its_own_group() -> Self {
        Self {
            process: Command::new("sleep")
                .arg("600")
                .process_group(OWN_PROCESS_GROUP)
                .stdin(Stdio::null())
                .spawn()
                .unwrap(),
        }
    }

    fn pid(&self) -> u32 {
        self.process.id()
    }

    fn start_time(&self) -> Timestamp {
        start_time_of_process(self.pid()).expect("the process runs")
    }

    fn has_ended(&mut self) -> bool {
        self.process.try_wait().unwrap().is_some()
    }

    fn wait_for_its_end(&mut self) {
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

fn record_a_gate_of_the_earlier_daemon(stage: &TaskStage, pid: u32, started_at: Timestamp) {
    let project_directory = DataDirectory::at(stage.stage.data_directory())
        .project_directory(PROJECT)
        .unwrap();
    let mut journal = Journal::open(&project_directory, Timestamp::now()).unwrap();
    journal
        .append(Occurrence::new(
            Timestamp::now(),
            EventKind::GateStarted {
                command: COMMAND_OF_A_LONG_PROCESS.to_owned(),
                pid,
                started_at: Some(started_at),
            },
        ))
        .unwrap();
}

#[tokio::test]
async fn gate_process_that_outlived_the_daemon_is_ended_at_the_next_start() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let pid_file_of_the_child = stage.root().join("gate-child.pid");
    stage.write_workflow(
        "feature",
        &format!(
            r#"
[[step]]
id = "implement"
instruction = "Make the gate pass."
gate = ["test -f {pid_file} && exit 0; bash -c 'set -m; sleep 600 & echo $! > {pid_file}; wait'"]
base_gate = false
"#,
            pid_file = pid_file_of_the_child.display()
        ),
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_started");
    let [gate_started] = events_named(&events, "gate_started")[..] else {
        panic!("the gate started once: {:#?}", names_of(&events));
    };
    let EventKind::GateStarted { pid: shell, .. } = gate_started.occurrence.kind else {
        panic!("not a start of a gate command");
    };
    wait_until("the gate to start its child", || {
        fs::read_to_string(&pid_file_of_the_child).is_ok_and(|written| written.ends_with('\n'))
    });
    let child: u32 = fs::read_to_string(&pid_file_of_the_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();

    stage.kill_daemon();
    let processes_outlived_the_daemon = process_is_alive(shell) && process_is_alive(child);
    stage.start_daemon_again();

    assert!(processes_outlived_the_daemon);
    wait_until("the processes of the earlier gate to end", || {
        !process_is_alive(shell) && !process_is_alive(child)
    });
    stage.events_with(1, "task_closed");
}

#[tokio::test]
async fn process_with_a_recorded_pid_is_ended_only_when_its_start_time_is_the_recorded_one() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let _client = client_with_the_project(&stage).await;
    stage.kill_daemon();
    let mut process_of_the_earlier_daemon = LongProcess::started_in_its_own_group();
    let mut process_of_someone_else = LongProcess::started_in_its_own_group();
    record_a_gate_of_the_earlier_daemon(
        &stage,
        process_of_someone_else.pid(),
        process_of_someone_else.start_time() - SignedDuration::from_hours(1),
    );
    record_a_gate_of_the_earlier_daemon(
        &stage,
        process_of_the_earlier_daemon.pid(),
        process_of_the_earlier_daemon.start_time(),
    );

    stage.start_daemon_again();

    process_of_the_earlier_daemon.wait_for_its_end();
    assert!(!process_of_someone_else.has_ended());
}
