mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;
use std::process::Command;

use artel_proto::EventKind;
use task_client::{client_with_the_project, created_task, soon};
use task_stage::{TaskStage, events_named, process_is_alive};

const START_THE_SERVER: &str =
    "(echo ready > server.log; exec sleep 300) & echo $! > server.pid; echo started";

const ASK_THE_SERVER: &str = "until test -s server.log; do sleep 0.1; done; \
                              kill -0 $(cat server.pid) && cat server.log";

struct ServerOfTheGate {
    pid: u32,
}

impl Drop for ServerOfTheGate {
    fn drop(&mut self) {
        let _it_may_have_ended = Command::new("kill").arg(self.pid.to_string()).output();
    }
}

#[tokio::test]
async fn gate_ends_while_its_background_process_lives_and_the_next_command_sees_its_work() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "three_turns");
    stage.write_workflow(
        "feature",
        &format!(
            "[[step]]\nid = \"implement\"\ninstruction = \"Make the gate pass.\"\ngate = [{START_THE_SERVER:?}, {ASK_THE_SERVER:?}]\nbase_gate = false\n"
        ),
    );
    let mut client = client_with_the_project(&stage).await;

    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "gate_finished");
    let server = ServerOfTheGate {
        pid: fs::read_to_string(stage.copy_directory().join("server.pid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap(),
    };

    assert!(process_is_alive(server.pid));
    let commands_and_outputs: Vec<(EventKind, String)> =
        events_named(&events, "gate_command_finished")
            .into_iter()
            .map(|event| (event.occurrence.kind.clone(), stage.body_text(event)))
            .collect();
    assert_eq!(
        commands_and_outputs,
        [
            (
                EventKind::GateCommandFinished {
                    command: START_THE_SERVER.to_owned(),
                    exit_code: Some(0),
                    timed_out: false,
                },
                "started\n".to_owned()
            ),
            (
                EventKind::GateCommandFinished {
                    command: ASK_THE_SERVER.to_owned(),
                    exit_code: Some(0),
                    timed_out: false,
                },
                "ready\n".to_owned()
            ),
        ]
    );
    assert_eq!(
        events_named(&events, "gate_finished")[0].occurrence.kind,
        EventKind::GateFinished { passed: true }
    );
}
