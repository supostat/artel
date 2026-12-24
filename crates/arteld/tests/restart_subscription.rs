mod daemon_stage;
mod task_client;
mod task_stage;

use std::collections::BTreeMap;

use artel_proto::{Event, EventFeed};
use task_client::{client_after_a_restart, client_with_the_project, created_task, soon};
use task_stage::{PROJECT, TaskStage, name_of};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

async fn feed_after(stage: &TaskStage, last_seen: Option<u64>) -> EventFeed {
    let last_seen_sequence_numbers: BTreeMap<String, u64> = last_seen
        .into_iter()
        .map(|last_seen| (PROJECT.to_owned(), last_seen))
        .collect();
    soon(
        client_after_a_restart(stage)
            .await
            .subscribe(Some(PROJECT.to_owned()), last_seen_sequence_numbers),
    )
    .await
    .unwrap()
}

async fn events_up_to(feed: &mut EventFeed, last_sequence_number: u64) -> Vec<Event> {
    let mut events = Vec::new();
    loop {
        let event = soon(feed.next_event()).await.unwrap();
        let is_the_last = event.sequence_number >= last_sequence_number;
        events.push(event);
        if is_the_last {
            return events;
        }
    }
}

fn sequence_numbers_of(events: &[Event]) -> Vec<u64> {
    events.iter().map(|event| event.sequence_number).collect()
}

#[tokio::test]
async fn subscriber_with_a_cursor_gets_every_event_after_the_restart_and_none_twice() {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), "single_turn");
    stage.write_workflow("feature", ONE_STEP);
    let mut client = client_with_the_project(&stage).await;
    let mut feed_before_the_restart = feed_after(&stage, None).await;
    let task = created_task(&mut client, "feature").await;
    let waiting_for_the_signal = stage.events_with_attention(1, "no_ready_signal");
    let last_seen = waiting_for_the_signal.last().unwrap().sequence_number;
    let seen_before_the_restart = events_up_to(&mut feed_before_the_restart, last_seen).await;

    stage.kill_daemon();
    let feed_of_the_killed_daemon = soon(feed_before_the_restart.next_event()).await;
    stage.start_daemon_again();
    let mut client = client_after_a_restart(&stage).await;
    soon(client.signal_ready(&task)).await.unwrap();
    let journal_when_the_task_closed = stage.events_with(2, "copy_script_finished");
    let mut feed_after_the_restart = feed_after(&stage, Some(last_seen)).await;
    let end_at_the_subscription = feed_after_the_restart.journal_ends_at_subscription()[PROJECT];
    let missed = events_up_to(&mut feed_after_the_restart, end_at_the_subscription).await;
    created_task(&mut client, "feature").await;
    let first_live_event = soon(feed_after_the_restart.next_event()).await.unwrap();

    assert!(feed_of_the_killed_daemon.is_err());
    assert_eq!(
        sequence_numbers_of(&seen_before_the_restart),
        (1..=last_seen).collect::<Vec<_>>()
    );
    assert_eq!(
        sequence_numbers_of(&missed),
        (last_seen + 1..=end_at_the_subscription).collect::<Vec<_>>()
    );
    let journal_after_the_cursor: Vec<Event> = stage
        .events()
        .into_iter()
        .filter(|event| {
            event.sequence_number > last_seen && event.sequence_number <= end_at_the_subscription
        })
        .collect();
    assert_eq!(missed, journal_after_the_cursor);
    assert_eq!(name_of(&missed[0]), "daemon_started");
    assert!(
        end_at_the_subscription >= journal_when_the_task_closed.last().unwrap().sequence_number
    );
    assert_eq!(
        (
            first_live_event.sequence_number,
            name_of(&first_live_event).as_str()
        ),
        (end_at_the_subscription + 1, "task_created")
    );
}
