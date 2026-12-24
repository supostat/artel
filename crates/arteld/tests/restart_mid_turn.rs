mod daemon_stage;
mod task_client;
mod task_stage;

use artel_proto::{Event, EventKind, TaskOutcome};
use task_client::{client_with_the_project, created_task};
use task_stage::{
    SCRIPTED_AGENT, TaskStage, events_named, name_of, names_of, process_is_alive, wait_until,
};

const IMPLEMENT_THEN_REVIEW_BY_THE_SAME_AGENT: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."

[[step]]
id = "review"
instruction = "Review the feature."
"#;

const NOTE_ABOUT_THE_INTERRUPTION: &str = "The previous turn was interrupted before it finished. \
                                           Continue the step.\n\nTask: Add the cursor\n\nReview \
                                           the feature.";

struct InterruptedTask {
    stage: TaskStage,
    agent_of_the_earlier_daemon: u32,
    events: Vec<Event>,
    events_after_the_restart: Vec<Event>,
}

async fn task_interrupted_in_its_second_turn(scenario: &str) -> InterruptedTask {
    let mut stage = TaskStage::with_one_agent(env!("CARGO_BIN_EXE_arteld"), scenario);
    stage.write_workflow("feature", IMPLEMENT_THEN_REVIEW_BY_THE_SAME_AGENT);
    let mut client = client_with_the_project(&stage).await;
    created_task(&mut client, "feature").await;
    let events_before_the_restart = stage.events_when("a tool call of the second turn", |events| {
        events
            .iter()
            .any(|event| name_of(event) == "tool_call" && event.occurrence.turn == Some(2))
    });
    let [agent_started] = events_named(&events_before_the_restart, "agent_started")[..] else {
        panic!(
            "one agent started: {:#?}",
            names_of(&events_before_the_restart)
        );
    };
    let EventKind::AgentStarted {
        pid: agent_of_the_earlier_daemon,
        ..
    } = agent_started.occurrence.kind
    else {
        panic!("not a start of an agent");
    };

    stage.kill_daemon();
    stage.start_daemon_again();
    let events = stage.events_with(1, "task_closed");

    InterruptedTask {
        agent_of_the_earlier_daemon,
        events_after_the_restart: stage
            .events_since_the_last_start_of_the_daemon()
            .into_iter()
            .filter(|event| event.occurrence.task.is_some())
            .collect(),
        events,
        stage,
    }
}

fn sessions_opened(events: &[Event]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|event| match &event.occurrence.kind {
            EventKind::SessionOpened { session } => Some(session.as_str()),
            _ => None,
        })
        .collect()
}

fn steps_and_outcomes_of_closed_tasks(events: &[Event]) -> Vec<(u64, TaskOutcome)> {
    events
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::TaskClosed { outcome, steps, .. } => Some((steps, outcome)),
            _ => None,
        })
        .collect()
}

fn turns_of(events: &[Event], kind_name: &str) -> Vec<Option<u64>> {
    events
        .iter()
        .filter(|event| name_of(event) == kind_name)
        .map(|event| event.occurrence.turn)
        .collect()
}

#[tokio::test]
async fn agent_that_loads_sessions_continues_its_session_after_the_interrupted_turn() {
    let interrupted = task_interrupted_in_its_second_turn("daemon-restart").await;
    let InterruptedTask {
        stage,
        agent_of_the_earlier_daemon,
        events,
        events_after_the_restart,
    } = &interrupted;

    let names_after_the_restart = names_of(events_after_the_restart);
    assert_eq!(
        names_after_the_restart[..5],
        [
            "turn_interrupted",
            "agent_started",
            "agent_capabilities",
            "session_loaded",
            "session_opened",
        ],
        "{names_after_the_restart:#?}"
    );
    assert_eq!(turns_of(events, "turn_interrupted"), [Some(2)]);
    assert_eq!(sessions_opened(events), ["session-1", "session-1"]);
    assert_eq!(
        turns_of(events, "turn_started"),
        [Some(1), Some(2), Some(3)]
    );
    assert_eq!(turns_of(events, "tool_call"), [Some(1), Some(1), Some(2)]);
    assert_eq!(
        stage.prompt_of_turn(SCRIPTED_AGENT, 3),
        NOTE_ABOUT_THE_INTERRUPTION
    );
    assert_eq!(
        steps_and_outcomes_of_closed_tasks(events),
        [(2, TaskOutcome::Done)]
    );
    wait_until("the agent of the earlier daemon to end", || {
        !process_is_alive(*agent_of_the_earlier_daemon)
    });
}

#[tokio::test]
async fn agent_that_cannot_load_sessions_gets_a_new_session_with_the_summaries_and_the_changes() {
    let interrupted = task_interrupted_in_its_second_turn("daemon-restart-without-load").await;
    let InterruptedTask {
        stage,
        agent_of_the_earlier_daemon,
        events,
        events_after_the_restart,
    } = &interrupted;

    let names_after_the_restart = names_of(events_after_the_restart);
    assert_eq!(
        names_after_the_restart[..4],
        [
            "turn_interrupted",
            "agent_started",
            "agent_capabilities",
            "session_opened",
        ],
        "{names_after_the_restart:#?}"
    );
    assert_eq!(events_named(events, "session_loaded"), Vec::<&_>::new());
    assert_eq!(sessions_opened(events), ["session-1", "session-2"]);
    assert_eq!(
        turns_of(events, "turn_started"),
        [Some(1), Some(2), Some(3)]
    );
    let prompt_after_the_restart = stage.prompt_of_turn(SCRIPTED_AGENT, 3);
    let briefing_before_the_changes = "You continue a task that another session worked on.\n\n\
                                       Steps passed so far:\n\
                                       - `implement`: The cursor is kept in the header.\n\n\
                                       Changes of the working copy since the task started:\n";
    assert!(
        prompt_after_the_restart.starts_with(briefing_before_the_changes),
        "prompt: {prompt_after_the_restart}"
    );
    assert!(
        prompt_after_the_restart.contains("feature.txt")
            && prompt_after_the_restart.contains("+cursor"),
        "prompt: {prompt_after_the_restart}"
    );
    assert!(
        prompt_after_the_restart.ends_with(&format!("\n\n{NOTE_ABOUT_THE_INTERRUPTION}")),
        "prompt: {prompt_after_the_restart}"
    );
    wait_until("the agent of the earlier daemon to end", || {
        !process_is_alive(*agent_of_the_earlier_daemon)
    });
}
