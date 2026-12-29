mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{
    AttentionReason, ChosenAnswer, Event, EventKind, ListedAttention, OperatorClient, TaskAddress,
    TaskOutcome,
};
use task_client::{
    accept_the_changed_files, client_with_the_project, created_task, only_attention_item, soon,
    task_of,
};
use task_stage::{SCRIPTED_AGENT, TaskStage, events_named, name_of, process_is_alive, wait_until};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

struct TaskOverItsLimit {
    stage: TaskStage,
    client: OperatorClient,
    task: TaskAddress,
    item: ListedAttention,
    events: Vec<Event>,
}

async fn task_whose_turn_ran_over_its_limit() -> TaskOverItsLimit {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "turn-over-its-limit");
    stage.write_workflow("feature", ONE_STEP);
    stage.write_project_config("turn_timeout = \"2s\"\n");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let events = stage.events_with_attention(1, "turn_timed_out");
    let item = only_attention_item(&mut client).await;
    TaskOverItsLimit {
        stage,
        client,
        task,
        item,
        events,
    }
}

fn answer(option: &str) -> ChosenAnswer {
    ChosenAnswer::Option(option.to_owned())
}

#[tokio::test]
async fn turn_over_the_limit_of_the_project_is_cancelled_and_shown_to_the_human() {
    let TaskOverItsLimit {
        mut client,
        task,
        item,
        events,
        stage: _stage,
    } = task_whose_turn_ran_over_its_limit().await;

    let from_the_timeout: Vec<String> = events
        .iter()
        .map(name_of)
        .skip_while(|name| name != "turn_timed_out")
        .collect();
    assert_eq!(
        from_the_timeout,
        ["turn_timed_out", "turn_ended", "attention_raised"]
    );
    assert_eq!(
        events_named(&events, "turn_ended")[0].occurrence.kind,
        EventKind::TurnEnded {
            stop_reason: "cancelled".to_owned()
        }
    );
    assert_eq!(item.reason, AttentionReason::TurnTimedOut);
    assert_eq!(item.step.as_deref(), Some("implement"));
    assert_eq!(
        item.question,
        "The turn of the agent was stopped because it ran longer than its time limit. \
         Give the step another turn or abandon the task?"
    );
    let answers: Vec<&str> = item
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(answers, ["retry", "abandon"]);
    assert_eq!(item.output, None);
    let shown = soon(client.show_task(&task)).await.unwrap();
    assert_eq!((shown.stalled, shown.last_turn), (None, 1));
}

#[tokio::test]
async fn retry_gives_the_same_session_a_turn_with_the_limit_the_config_holds_now() {
    let TaskOverItsLimit {
        stage,
        mut client,
        task,
        item,
        ..
    } = task_whose_turn_ran_over_its_limit().await;

    stage.write_project_config("turn_timeout = \"5m\"\n");
    accept_the_changed_files(&mut client).await;
    soon(client.answer_attention(&task, item.number, answer("retry")))
        .await
        .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(events_named(&events, "turn_timed_out").len(), 1);
    assert_eq!(events_named(&events, "session_opened").len(), 1);
    assert_eq!(events_named(&events, "turn_started").len(), 2);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 2),
        "The previous turn was interrupted before it finished. Continue the step.\n\n\
         Task: Add the cursor\n\nImplement the feature."
    );
}

#[tokio::test]
async fn abandon_closes_the_task_and_ends_its_agent() {
    let TaskOverItsLimit {
        mut client,
        task,
        item,
        events,
        stage: _stage,
    } = task_whose_turn_ran_over_its_limit().await;
    let EventKind::AgentStarted { pid, .. } =
        events_named(&events, "agent_started")[0].occurrence.kind
    else {
        panic!("not a start of an agent");
    };

    let abandoned = soon(client.answer_attention(&task, item.number, answer("abandon")))
        .await
        .unwrap();

    assert_eq!(task_of(abandoned).outcome, Some(TaskOutcome::Abandoned));
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
    wait_until("the agent of the abandoned task to end", || {
        !process_is_alive(pid)
    });
}
