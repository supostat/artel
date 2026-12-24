mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::ListedGateTally;
use task_client::{client_with_the_project, created_task, refusal_of, soon};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage};

const STEP_WITH_A_CHECK: &str = r#"
[[step]]
id = "implement"
instruction = "Make the check pass."
gate = ["sh check.sh"]
base_gate = false
"#;

const CHECK_SCRIPT: &str = r#"for part in 1 2 3 4 5; do echo "checked part $part"; done
if test -f fixed.txt; then
    echo "all parts hold"
else
    echo "fixed.txt is missing" >&2
    exit 7
fi
"#;

#[tokio::test]
async fn visit_with_a_red_and_then_a_green_gate_is_one_visit_not_passed_on_the_first_attempt() {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "red-then-green-gate");
    stage.commit_into_repository("check.sh", CHECK_SCRIPT);
    stage.write_workflow("feature", STEP_WITH_A_CHECK);
    let mut client = client_with_the_project(&stage).await;
    let statistics_before_any_gate = soon(client.gate_statistics(None)).await.unwrap();
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with(1, "task_closed");

    let statistics_of_every_project = soon(client.gate_statistics(None)).await.unwrap();
    let statistics_of_the_project = soon(client.gate_statistics(Some(PROJECT.to_owned())))
        .await
        .unwrap();
    let statistics_of_a_missing_project =
        soon(client.gate_statistics(Some("ghost".to_owned()))).await;

    assert_eq!(statistics_before_any_gate, []);
    let one_visit_that_took_two_attempts = [ListedGateTally {
        agent: SCRIPTED_AGENT.to_owned(),
        role: "implement".to_owned(),
        visits: 1,
        passed_first_attempt: 0,
        attempts: 2,
        turns: 2,
        ceiling_stops: 0,
    }];
    assert_eq!(
        statistics_of_every_project,
        one_visit_that_took_two_attempts
    );
    assert_eq!(statistics_of_the_project, one_visit_that_took_two_attempts);
    assert_eq!(
        refusal_of(statistics_of_a_missing_project),
        "project `ghost` is not registered"
    );
}
