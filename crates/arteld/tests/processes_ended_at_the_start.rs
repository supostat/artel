mod daemon_stage;
mod killed_keeper;
mod task_client;
mod task_stage;

use std::path::Path;

use artel_proto::{Event, OperatorClient};
use daemon_stage::Place;
use killed_keeper::{kill_the_keeper, only_note_on};
use task_client::{client_with_the_project, created_task};
use task_stage::{TaskStage, events_named, wait_until};

const BYTES_THAT_MAKE_THE_END_OF_A_PROCESS_LONG: usize = 300_000_000;

const AGENT_THAT_HANGS_IN_ITS_TURN: &str = r#"
answer() {
  read -r request
  number=$(printf '%s' "$request" | sed -E 's/.*"id":("[^"]*"|[0-9]+).*/\1/')
  printf '{"jsonrpc":"2.0","id":%s,"result":%s}\n' "$number" "$1"
}
answer '{"protocolVersion":1,"agentCapabilities":{}}'
answer '{"sessionId":"session-1"}'
exec sleep 600
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

fn process_that_is_long_to_end(mark_of_its_start: &Path) -> String {
    format!(
        r#"perl -e '$held = "x" x {BYTES_THAT_MAKE_THE_END_OF_A_PROCESS_LONG}; open(MARK, ">", shift); sleep 600' {}"#,
        mark_of_its_start.display()
    )
}

fn step_whose_first_gate_is_long_to_end(mark_of_the_first_gate: &Path) -> String {
    format!(
        r#"{ONE_STEP}gate = ['''
test -f {} && exit 0
{}
exit 1
''']
base_gate = false
"#,
        mark_of_the_first_gate.display(),
        process_that_is_long_to_end(mark_of_the_first_gate),
    )
}

async fn stage_with_a_hung_agent_that_is_long_to_end() -> (TaskStage, OperatorClient) {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    let mark_of_the_process = stage.root().join("process-of-the-agent");
    stage.start_the_agent_by_shell(&format!(
        "{} > /dev/null 2>&1 &\n{AGENT_THAT_HANGS_IN_ITS_TURN}",
        process_that_is_long_to_end(&mark_of_the_process)
    ));
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_started");
    wait_until("the process of the agent", || mark_of_the_process.exists());
    (stage, client)
}

fn assert_nobody_was_unknown_to_the_arteld_that_started_again(stage: &mut TaskStage) {
    let events = stage.events_since_the_last_start_of_the_daemon();
    stage.stop_daemon();
    assert_eq!(
        events_named(&events, "unknown_processes_found"),
        Vec::<&Event>::new()
    );
}

#[tokio::test]
async fn gate_that_arteld_ends_at_its_start_is_not_unknown_to_it() {
    let _place = Place::on_its_own();
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "step-done");
    let mark_of_the_first_gate = stage.root().join("first-gate");
    stage.write_workflow(
        "feature",
        &step_whose_first_gate_is_long_to_end(&mark_of_the_first_gate),
    );
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    stage.events_with(1, "gate_started");
    wait_until("the process of the gate", || {
        mark_of_the_first_gate.exists()
    });

    stage.kill_daemon();
    stage.start_daemon_again();

    assert_nobody_was_unknown_to_the_arteld_that_started_again(&mut stage);
}

#[tokio::test]
async fn agent_that_arteld_ends_at_its_start_is_not_unknown_to_it() {
    let _place = Place::on_its_own();
    let (mut stage, _client) = stage_with_a_hung_agent_that_is_long_to_end().await;

    stage.kill_daemon();
    stage.start_daemon_again();

    assert_nobody_was_unknown_to_the_arteld_that_started_again(&mut stage);
}

#[tokio::test]
async fn agent_without_its_keeper_that_arteld_ends_at_its_start_is_not_unknown_to_it() {
    let _place = Place::on_its_own();
    let (mut stage, _client) = stage_with_a_hung_agent_that_is_long_to_end().await;
    let note = only_note_on(&stage);

    stage.kill_daemon();
    kill_the_keeper(&note);
    stage.start_daemon_again();

    assert_nobody_was_unknown_to_the_arteld_that_started_again(&mut stage);
}
