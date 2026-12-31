mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{AttentionReason, ChosenAnswer, StepProgress};
use daemon_stage::Place;
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, names_of};

const PLAN_WITH_AN_APPROVAL_THEN_IMPLEMENT: &str = r#"
[[step]]
id = "plan"
instruction = "Write the plan into PLAN.md."
approve = true

[[step]]
id = "implement"
instruction = "Implement the plan."
gate = ["test -f PLAN.md", "test -f feature.txt"]
base_gate = false
"#;

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

#[tokio::test]
async fn task_that_waited_for_an_approval_waits_for_the_same_approval_after_the_restart() {
    let _place = Place::on_its_own();
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "green-gate");
    stage.write_workflow("feature", PLAN_WITH_AN_APPROVAL_THEN_IMPLEMENT);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    stage.events_with_attention(1, "approval");
    let approval_before_the_restart = only_attention_item(&mut client).await;
    let shown_before_the_restart = soon(client.show_task(&task)).await.unwrap();

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let approval_after_the_restart = only_attention_item(&mut client).await;
    let shown_after_the_restart = soon(client.show_task(&task)).await.unwrap();
    let shown_before_the_restart_was_the_same = shown_before_the_restart == shown_after_the_restart;
    let names_while_waiting = names_of(&stage.events_since_the_last_start_of_the_daemon());
    soon(client.approve_step(&task)).await.unwrap();
    stage.events_with_attention(2, "no_ready_signal");
    soon(client.signal_ready(&task)).await.unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        approval_before_the_restart.reason,
        AttentionReason::Approval
    );
    assert_eq!(approval_after_the_restart, approval_before_the_restart);
    assert!(
        shown_before_the_restart_was_the_same,
        "after the restart: {shown_after_the_restart:#?}"
    );
    assert_eq!(
        shown_after_the_restart
            .steps
            .iter()
            .map(|step| (step.id.as_str(), step.progress))
            .collect::<Vec<_>>(),
        [
            ("plan", StepProgress::Current),
            ("implement", StepProgress::Waiting)
        ]
    );
    assert_eq!(names_while_waiting, ["daemon_started"]);
    assert_eq!(events_named(&events, "turn_interrupted"), Vec::<&_>::new());
    assert_eq!(
        events_named(&events, "step_passed")
            .into_iter()
            .map(|event| event.occurrence.step.as_deref())
            .collect::<Vec<_>>(),
        [Some("plan"), Some("implement")]
    );
}

#[tokio::test]
async fn question_of_the_agent_waits_for_the_same_answer_after_the_restart() {
    let _place = Place::on_its_own();
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "agent-signals");
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with_attention(1, "agent_question");
    stage.events_with(1, "turn_ended");
    let question_before_the_restart = only_attention_item(&mut client).await;

    stage.kill_daemon();
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    let question_after_the_restart = only_attention_item(&mut client).await;
    let names_while_waiting = names_of(&stage.events_since_the_last_start_of_the_daemon());
    soon(client.answer_attention(
        &task,
        question_after_the_restart.number,
        ChosenAnswer::Option("2".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with_attention(1, "blocked");

    assert_eq!(
        question_before_the_restart.reason,
        AttentionReason::AgentQuestion
    );
    assert_eq!(question_after_the_restart, question_before_the_restart);
    assert_eq!(names_while_waiting, ["daemon_started"]);
    assert_eq!(events_named(&events, "turn_interrupted"), Vec::<&_>::new());
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        "The human answered your question \"Where does the cursor live?\": In the body"
    );
}
