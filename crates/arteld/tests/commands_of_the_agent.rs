mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::EventKind;
use rustix::process::{Pid, Signal, getpgid, kill_process};
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{
    TaskStage, events_named, names_of, pid_of_the_agent_kept_by, process_is_alive, wait_until,
};

const STEP_WITHOUT_A_GATE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

struct RunningCommand {
    keeper: u32,
    agent: u32,
    command: u32,
}

impl RunningCommand {
    fn of_the_agent_on(stage: &TaskStage) -> Self {
        let events = stage.events_with(1, "turn_started");
        let [agent_started] = events_named(&events, "agent_started")[..] else {
            panic!("one agent started: {:#?}", names_of(&events));
        };
        let EventKind::AgentStarted { pid: keeper, .. } = agent_started.occurrence.kind else {
            panic!("not a start of an agent");
        };
        let pid_file = stage.copy_directory().join("command.pid");
        wait_until("the agent to start its command", || {
            fs::read_to_string(&pid_file).is_ok_and(|written| written.ends_with('\n'))
        });
        let command = fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        Self {
            keeper,
            agent: pid_of_the_agent_kept_by(keeper),
            command,
        }
    }

    fn runs_in_a_group_of_its_own(&self) -> bool {
        group_of(self.command) != group_of(self.agent)
    }

    fn wait_for_the_end(&self) {
        wait_until("the keeper to end", || !process_is_alive(self.keeper));
        wait_until("the agent to end", || !process_is_alive(self.agent));
        wait_until("the command of the agent to end", || {
            !process_is_alive(self.command)
        });
    }
}

fn group_of(pid: u32) -> Pid {
    getpgid(Pid::from_raw(i32::try_from(pid).unwrap())).unwrap()
}

fn stage() -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "command-in-its-own-group");
    stage.write_workflow("feature", STEP_WITHOUT_A_GATE);
    stage
}

#[tokio::test]
async fn abandoned_task_leaves_no_command_of_its_agent_running() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let running_command = RunningCommand::of_the_agent_on(&stage);
    assert!(running_command.runs_in_a_group_of_its_own());

    soon(client.abandon_task(&task)).await.unwrap();

    running_command.wait_for_the_end();
}

#[tokio::test]
async fn stopped_daemon_leaves_no_command_of_its_agent_running() {
    let mut stage = stage();
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let running_command = RunningCommand::of_the_agent_on(&stage);
    assert!(running_command.runs_in_a_group_of_its_own());

    stage.stop_daemon();

    running_command.wait_for_the_end();
}

#[tokio::test]
async fn killed_agent_leaves_no_command_running_beside_the_agent_that_continues() {
    let stage = stage();
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let running_command = RunningCommand::of_the_agent_on(&stage);
    assert!(running_command.runs_in_a_group_of_its_own());

    let agent = Pid::from_raw(i32::try_from(running_command.agent).unwrap()).unwrap();
    kill_process(agent, Signal::KILL).unwrap();
    stage.events_with(2, "turn_started");

    assert!(!process_is_alive(running_command.command));
}
