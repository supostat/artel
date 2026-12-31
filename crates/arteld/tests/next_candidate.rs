mod client_after_a_while;
mod daemon_stage;
mod journal_in_the_past;
mod task_client;
mod task_stage;

use std::fs;

use artel_proto::{ChosenAnswer, Event, EventKind, ProviderFailure};
use client_after_a_while::{
    client_after_seconds_without_the_daemon, client_of_the_stopped_daemon_started_after,
};
use daemon_stage::Place;
use task_client::{client_with_the_project, created_task, only_attention_item, soon};
use task_stage::{ScriptedAgent, TaskStage, events_named};

const ONE_STEP: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
"#;

const TWO_STEPS_OF_ONE_ROLE: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "document"
role = "implement"
instruction = "Document the feature."
"#;

const FIRST_AGENT: &str = "first";
const SECOND_AGENT: &str = "second";
const BOTH_AGENTS: &str = r#"implement = ["first", "second"]"#;
const ONLY_THE_SECOND_AGENT: &str = r#"implement = ["second"]"#;
const SCENARIO_WITH_MODES: &str = "permission-modes";
const MODE_NO_AGENT_OFFERS: &str = "nowhere-offered";
const SECONDS_LONGER_THAN_THE_FIRST_PAUSE: i64 = 60;

fn stage_with(first: ScriptedAgent<'_>, second: ScriptedAgent<'_>, workflow: &str) -> TaskStage {
    let stage = TaskStage::with_described_agents(
        env!("CARGO_BIN_EXE_arteld"),
        &[first, second],
        BOTH_AGENTS,
    );
    stage.write_workflow("feature", workflow);
    stage
}

fn agent_playing<'names>(name: &'names str, scenario: &'names str) -> ScriptedAgent<'names> {
    ScriptedAgent {
        name,
        scenario,
        permission_mode: None,
    }
}

fn change_the_shared_config(stage: &TaskStage, written: &str, replacement: &str) {
    let shared_config_file = stage.stage.shared_config_file();
    let config = fs::read_to_string(&shared_config_file).unwrap();
    assert!(config.contains(written), "no {written:?} in {config}");
    fs::write(shared_config_file, config.replacen(written, replacement, 1)).unwrap();
}

fn agents_of<'events>(events: &'events [Event], kind_name: &str) -> Vec<&'events str> {
    events_named(events, kind_name)
        .into_iter()
        .map(|event| event.occurrence.agent.as_deref().unwrap())
        .collect()
}

fn next_agent_after_the_outage(events: &[Event]) -> Option<&str> {
    let [interrupted] = events_named(events, "turn_interrupted")[..] else {
        panic!("one turn was interrupted: {events:#?}");
    };
    let EventKind::TurnInterrupted {
        failure: Some(ProviderFailure::ProviderUnavailable),
        next_agent,
        next_turn_at,
    } = &interrupted.occurrence.kind
    else {
        panic!("not an outage of the provider: {interrupted:?}");
    };
    assert_eq!(next_turn_at.is_some(), next_agent.is_none());
    next_agent.as_deref()
}

#[tokio::test]
async fn next_candidate_takes_a_step_nobody_worked_on_and_the_next_step_starts_from_the_first() {
    let stage = stage_with(
        agent_playing(FIRST_AGENT, "provider-unavailable-before-the-second-step"),
        agent_playing(SECOND_AGENT, "step-done"),
        TWO_STEPS_OF_ONE_ROLE,
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    let events = stage.events_with(1, "task_closed");

    assert_eq!(next_agent_after_the_outage(&events), Some(SECOND_AGENT));
    assert_eq!(
        agents_of(&events, "turn_started"),
        [FIRST_AGENT, SECOND_AGENT, FIRST_AGENT]
    );
    assert_eq!(agents_of(&events, "agent_rejected"), Vec::<&str>::new());
    assert_eq!(
        events_named(&events, "provider_pause_ended"),
        Vec::<&_>::new()
    );
    assert_eq!(events_named(&events, "attention_raised"), Vec::<&_>::new());
    assert!(
        stage
            .prompt_of_turn(SECOND_AGENT, 1)
            .contains("Implement the feature.")
    );
}

#[tokio::test]
async fn agent_that_began_the_step_is_waited_for_and_goes_on_with_it() {
    let mut stage = stage_with(
        agent_playing(FIRST_AGENT, "provider-unavailable-after-a-tool-call"),
        agent_playing(SECOND_AGENT, "step-done"),
        ONE_STEP,
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_interrupted");
    client_after_seconds_without_the_daemon(&mut stage, SECONDS_LONGER_THAN_THE_FIRST_PAUSE).await;
    let events = stage.events_with(1, "task_closed");

    assert_eq!(next_agent_after_the_outage(&events), None);
    assert_eq!(events_named(&events, "provider_pause_ended").len(), 1);
    assert_eq!(
        agents_of(&events, "session_opened"),
        [FIRST_AGENT, FIRST_AGENT]
    );
    assert_eq!(stage.state_of(SECOND_AGENT).turns_taken().unwrap(), 0);
}

#[tokio::test]
async fn stand_in_that_does_not_start_is_followed_by_a_pause_and_the_first_candidate() {
    let mut stage = stage_with(
        agent_playing(FIRST_AGENT, "provider-unavailable-once"),
        ScriptedAgent {
            permission_mode: Some(MODE_NO_AGENT_OFFERS),
            ..agent_playing(SECOND_AGENT, SCENARIO_WITH_MODES)
        },
        ONE_STEP,
    );
    let mut client = client_with_the_project(&stage).await;

    created_task(&mut client, "feature").await;
    stage.events_with(1, "engagement_failed");
    client_after_seconds_without_the_daemon(&mut stage, SECONDS_LONGER_THAN_THE_FIRST_PAUSE).await;
    let events = stage.events_with(1, "task_closed");

    let [engagement_failed] = events_named(&events, "engagement_failed")[..] else {
        panic!("one engagement failed: {events:#?}");
    };
    assert!(matches!(
        engagement_failed.occurrence.kind,
        EventKind::EngagementFailed {
            next_turn_at: Some(_),
            ..
        }
    ));
    assert_eq!(next_agent_after_the_outage(&events), Some(SECOND_AGENT));
    assert_eq!(agents_of(&events, "agent_rejected"), [SECOND_AGENT]);
    assert_eq!(events_named(&events, "provider_pause_ended").len(), 1);
    assert_eq!(
        agents_of(&events, "turn_started"),
        [FIRST_AGENT, FIRST_AGENT]
    );
    assert_eq!(events_named(&events, "attention_raised"), Vec::<&_>::new());
}

#[tokio::test]
async fn agent_of_a_begun_step_that_does_not_start_is_replaced_only_by_the_human() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage_with(
        agent_playing(FIRST_AGENT, "provider-unavailable-after-a-tool-call"),
        agent_playing(SECOND_AGENT, "step-done"),
        ONE_STEP,
    );
    let mut client = client_with_the_project(&stage).await;
    let task = created_task(&mut client, "feature").await;
    stage.events_with(1, "turn_interrupted");
    stage.stop_daemon();
    change_the_shared_config(
        &stage,
        "env = [\"PATH\"]\n",
        &format!("env = [\"PATH\"]\npermission_mode = {MODE_NO_AGENT_OFFERS:?}\n"),
    );

    let mut client =
        client_of_the_stopped_daemon_started_after(SECONDS_LONGER_THAN_THE_FIRST_PAUSE, &mut stage)
            .await;
    let events_before_the_answer = stage.events_with_attention(1, "no_agent_engaged");
    let no_agent = only_attention_item(&mut client).await;
    change_the_shared_config(&stage, BOTH_AGENTS, ONLY_THE_SECOND_AGENT);
    soon(client.answer_attention(
        &task,
        no_agent.number,
        ChosenAnswer::Option("retry".to_owned()),
    ))
    .await
    .unwrap();
    let events = stage.events_with(1, "task_closed");

    assert_eq!(
        agents_of(&events_before_the_answer, "agent_rejected"),
        [FIRST_AGENT]
    );
    assert_eq!(
        agents_of(&events_before_the_answer, "session_opened"),
        [FIRST_AGENT]
    );
    assert_eq!(
        agents_of(&events, "turn_started"),
        [FIRST_AGENT, SECOND_AGENT]
    );
}
