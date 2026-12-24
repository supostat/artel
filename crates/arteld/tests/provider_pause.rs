mod daemon_stage;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{
    AttentionReason, ChosenAnswer, Event, EventKind, ListedAttention, MessageDelivery,
    OperatorClient, ProviderFailure, RestorePoint, StepMode, TaskAddress,
};
use jiff::{SignedDuration, Timestamp};
use task_client::{
    client_after_a_restart, client_with_the_project, created_task, only_attention_item, soon,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, attentions_raised, events_named, name_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const STEP_OF_ANOTHER_ROLE: &str = r#"
[[step]]
id = "review"
role = "review"
instruction = "Review the feature."
"#;

const SECONDS_OF_A_LASTING_OUTAGE: i64 = 360;
const FIELDS_WITH_A_MOMENT: [&str; 2] = ["time", "next_turn_at"];

struct LastingOutage {
    stage: TaskStage,
    client: OperatorClient,
    task: TaskAddress,
    item: ListedAttention,
    events: Vec<Event>,
}

fn stage_playing(scenario: &str) -> TaskStage {
    let stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", ONE_STEP);
    stage
}

fn end_of_the_pause(events: &[Event]) -> Timestamp {
    let last_interruption = events_named(events, "turn_interrupted").pop().unwrap();
    let EventKind::TurnInterrupted {
        failure: Some(ProviderFailure::ProviderUnavailable),
        next_agent: None,
        next_turn_at: Some(next_turn_at),
    } = last_interruption.occurrence.kind
    else {
        panic!("no pause after {last_interruption:?}");
    };
    next_turn_at
}

fn start_of_turn(events: &[Event], turn: u64) -> Timestamp {
    events_named(events, "turn_started")
        .into_iter()
        .find(|event| event.occurrence.turn == Some(turn))
        .unwrap()
        .occurrence
        .time
}

fn events_of(task: &TaskAddress, events: Vec<Event>) -> Vec<Event> {
    events
        .into_iter()
        .filter(|event| event.occurrence.task == Some(task.task))
        .collect()
}

fn turn_the_journal_back_by(seconds: i64, stage: &TaskStage) {
    let journal_directory = stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("journal");
    for entry in fs::read_dir(&journal_directory).unwrap() {
        let day_file = entry.unwrap().path();
        let earlier_lines: String = fs::read_to_string(&day_file)
            .unwrap()
            .lines()
            .map(|line| line_written_earlier(line, seconds))
            .collect();
        fs::write(&day_file, earlier_lines).unwrap();
    }
}

fn line_written_earlier(line: &str, seconds: i64) -> String {
    let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
    for field in FIELDS_WITH_A_MOMENT {
        if let Some(moment) = event.get_mut(field) {
            let written_at: Timestamp = moment.as_str().unwrap().parse().unwrap();
            *moment = (written_at - SignedDuration::from_secs(seconds))
                .to_string()
                .into();
        }
    }
    format!("{event}\n")
}

async fn client_after_seconds_without_the_daemon(
    stage: &mut TaskStage,
    seconds: i64,
) -> OperatorClient {
    stage.kill_daemon();
    turn_the_journal_back_by(seconds, stage);
    stage.start_daemon_again();
    client_after_a_restart(stage).await
}

async fn task_in_a_lasting_outage() -> LastingOutage {
    let mut stage = stage_playing("provider-unavailable-twice");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_interrupted");
    let mut client =
        client_after_seconds_without_the_daemon(&mut stage, SECONDS_OF_A_LASTING_OUTAGE).await;
    let events = stage.events_with_attention(1, "provider_unavailable");
    LastingOutage {
        item: only_attention_item(&mut client).await,
        stage,
        client,
        task,
        events,
    }
}

#[tokio::test]
async fn turn_waits_for_the_end_of_the_pause_through_a_restart_while_another_task_is_done() {
    let mut stage = TaskStage::with_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[
            (SCRIPTED_AGENT, "provider-unavailable-once"),
            ("reviewer", "step-done"),
        ],
        &format!("implement = [{SCRIPTED_AGENT:?}]\nreview = [\"reviewer\"]"),
    );
    stage.write_workflow("feature", ONE_STEP);
    stage.write_workflow("review", STEP_OF_ANOTHER_ROLE);
    let mut client = client_with_the_project(&stage).await;
    let paused_task = created_task(&mut client, "feature").await;
    let next_turn_at = end_of_the_pause(&stage.events_with(1, "turn_interrupted"));

    created_task(&mut client, "review").await;
    let other_task_closed_at = events_named(&stage.events_with(1, "task_closed"), "task_closed")[0]
        .occurrence
        .time;
    stage.kill_daemon();
    stage.start_daemon_again();
    let events = events_of(&paused_task, stage.events_with(2, "task_closed"));

    assert!(other_task_closed_at < next_turn_at);
    assert!(start_of_turn(&events, 2) >= next_turn_at);
    assert_eq!(events_named(&events, "provider_pause_ended").len(), 1);
    assert_eq!(events_named(&events, "turn_started").len(), 2);
    assert_eq!(events_named(&events, "attention_raised"), Vec::<&_>::new());
}

#[tokio::test]
async fn message_of_the_human_interrupts_the_pause() {
    let stage = stage_playing("provider-unavailable-once");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    let next_turn_at = end_of_the_pause(&stage.events_with(1, "turn_interrupted"));

    soon(client.send_message(&task, "Try again now", MessageDelivery::AfterTurn))
        .await
        .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert!(start_of_turn(&events, 2) < next_turn_at);
    assert_eq!(
        events_named(&events, "provider_pause_ended"),
        Vec::<&_>::new()
    );
    let prompt = stage.prompt_of_turn(SCRIPTED_AGENT, 2);
    assert!(prompt.ends_with("Try again now"), "prompt: {prompt}");
}

#[tokio::test]
async fn working_copy_can_be_restored_during_the_pause() {
    let stage = stage_playing("provider-unavailable-once");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_interrupted");

    let restoration = soon(client.restore_task(&task, RestorePoint::BeforeTurn(1))).await;

    assert!(restoration.is_ok(), "{restoration:?}");
}

#[tokio::test]
async fn switch_to_a_dialog_interrupts_the_pause_and_leaves_the_next_turn_to_the_human() {
    let stage = stage_playing("provider-unavailable-once");
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_interrupted");

    soon(client.set_mode(&task, StepMode::Dialog))
        .await
        .unwrap();
    let item = only_attention_item(&mut client).await;
    let turns_before_the_answer = events_named(&stage.events_of_the_task(), "turn_started").len();
    soon(client.answer_attention(&task, item.number, ChosenAnswer::Option("retry".to_owned())))
        .await
        .unwrap();
    stage.events_with(2, "turn_started");

    assert_eq!(item.reason, AttentionReason::ProviderUnavailable);
    assert!(
        !item.question.contains("The next turn starts at"),
        "{}",
        item.question
    );
    assert_eq!(turns_before_the_answer, 1);
}

#[tokio::test]
async fn pause_that_ended_without_the_daemon_gives_a_turn_and_a_lasting_outage_is_shown() {
    let LastingOutage {
        stage,
        item,
        events,
        ..
    } = task_in_a_lasting_outage().await;

    let next_turn_at = end_of_the_pause(&events);
    let began_at = start_of_turn(&events, 1);
    let [_, second_interruption] = events_named(&events, "turn_interrupted")[..] else {
        panic!("two turns were interrupted: {events:#?}");
    };
    assert_eq!(events_named(&events, "provider_pause_ended").len(), 1);
    assert_eq!(
        next_turn_at
            .duration_since(second_interruption.occurrence.time)
            .as_secs(),
        60
    );
    assert_eq!(item.reason, AttentionReason::ProviderUnavailable);
    assert_eq!(
        item.question,
        format!(
            "Agent `scripted` cannot reach its provider since {began_at:.0}. \
             The next turn starts at {next_turn_at:.0}. \
             Give the step a turn now or abandon the task?"
        )
    );
    let answers: Vec<&str> = item
        .options
        .iter()
        .map(|option| option.id.as_str())
        .collect();
    assert_eq!(answers, ["retry", "abandon"]);
    let shown_failure = item.output.unwrap();
    assert_eq!(shown_failure, stage.body_text(second_interruption));
    assert!(shown_failure.contains("Overloaded"), "{shown_failure}");
}

#[tokio::test]
async fn retry_interrupts_the_pause() {
    let LastingOutage {
        stage,
        mut client,
        task,
        item,
        events,
    } = task_in_a_lasting_outage().await;

    soon(client.answer_attention(&task, item.number, ChosenAnswer::Option("retry".to_owned())))
        .await
        .unwrap();
    let events_after_the_answer = stage.events_with(3, "turn_started");

    assert!(start_of_turn(&events_after_the_answer, 3) < end_of_the_pause(&events));
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}

#[tokio::test]
async fn item_about_the_outage_closes_with_the_first_tool_call_of_a_turn_that_goes_on() {
    let LastingOutage {
        mut stage, item, ..
    } = task_in_a_lasting_outage().await;

    let mut client =
        client_after_seconds_without_the_daemon(&mut stage, SECONDS_OF_A_LASTING_OUTAGE).await;
    let events = stage.events_with(1, "attention_resolved");

    let [.., tool_call, resolved] = &events[..] else {
        panic!("too few events: {events:#?}");
    };
    assert_eq!(name_of(tool_call), "tool_call");
    assert_eq!(tool_call.occurrence.turn, Some(3));
    assert_eq!(
        resolved.occurrence.kind,
        EventKind::AttentionResolved {
            raised: item.number,
            choice: None,
            text: None,
        }
    );
    assert_eq!(attentions_raised(&events, "provider_unavailable").len(), 1);
    assert_eq!(soon(client.list_attention()).await.unwrap(), []);
}
