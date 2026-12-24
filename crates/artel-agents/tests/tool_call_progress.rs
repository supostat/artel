mod agent_stage;

use std::time::Duration;

use agent_stage::{AgentStage, drafts_told_in, next_event, rest_of_the_turn};
use artel_agents::{AcpSession, SessionEvent};
use artel_proto::EventKind;
use jiff::Timestamp;
use serde_json::Value;

struct ReportedCall {
    title: String,
    kind: String,
    status: String,
    outputs: Vec<String>,
}

fn reported_calls(events: &[SessionEvent]) -> Vec<ReportedCall> {
    drafts_told_in(events)
        .into_iter()
        .filter_map(|(_, kind, body)| match kind {
            EventKind::ToolCall {
                title,
                kind,
                status,
                ..
            } => Some(ReportedCall {
                title: title.unwrap(),
                kind: kind.unwrap(),
                status: status.unwrap(),
                outputs: outputs_in(&body.unwrap()),
            }),
            _ => None,
        })
        .collect()
}

fn outputs_in(body: &str) -> Vec<String> {
    body.lines()
        .map(|update| serde_json::from_str::<Value>(update).unwrap())
        .filter_map(|update| {
            update["content"][0]["content"]["text"]
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

fn shown(reported: &[ReportedCall]) -> Vec<(&str, &str, &str)> {
    reported
        .iter()
        .map(|call| {
            (
                call.title.as_str(),
                call.kind.as_str(),
                call.status.as_str(),
            )
        })
        .collect()
}

async fn session_after_turns(stage: &AgentStage, turns: u64) -> AcpSession {
    let mut session = stage
        .open(&stage.agent_playing("tool-call-progress"), stage.setup())
        .await;
    for turn in 1..=turns {
        session.prompt(turn, "Work").unwrap();
        rest_of_the_turn(&mut session).await;
    }
    session
}

#[tokio::test]
async fn a_call_is_reported_whole_and_only_when_its_title_kind_or_status_changes() {
    let stage = AgentStage::new();
    let mut session = session_after_turns(&stage, 0).await;

    session.prompt(1, "Look around").unwrap();
    let reported = reported_calls(&rest_of_the_turn(&mut session).await);

    assert_eq!(
        shown(&reported),
        [
            ("Terminal", "execute", "pending"),
            ("git status", "execute", "pending"),
            ("git status", "execute", "completed"),
        ]
    );
    assert_eq!(reported[2].outputs, ["On branch", "On branch main"]);
}

#[tokio::test]
async fn output_of_a_call_left_unfinished_is_reported_before_the_turn_ends() {
    let stage = AgentStage::new();
    let mut session = session_after_turns(&stage, 1).await;

    session.prompt(2, "Run the tests").unwrap();
    let reported = reported_calls(&rest_of_the_turn(&mut session).await);

    assert_eq!(
        shown(&reported),
        [
            ("npm test", "execute", "in_progress"),
            ("npm test", "execute", "in_progress"),
        ]
    );
    assert_eq!(reported[1].outputs, ["1 test passed"]);
}

#[tokio::test]
async fn output_told_before_the_cancel_keeps_the_time_it_was_told() {
    let stage = AgentStage::new();
    let mut session = session_after_turns(&stage, 2).await;
    session.prompt(3, "Start the server").unwrap();
    let mut events = Vec::new();
    while shown(&reported_calls(&events)).len() < 2 {
        events.push(next_event(&mut session).await);
    }
    let nothing_is_told_while_the_call_goes_on =
        tokio::time::timeout(Duration::from_millis(300), session.next_event()).await;

    let cancelled_at = Timestamp::now();
    session.cancel().unwrap();
    events.extend(rest_of_the_turn(&mut session).await);

    assert!(nothing_is_told_while_the_call_goes_on.is_err());
    let outputs_with_their_time: Vec<(Vec<String>, bool, bool)> = events
        .iter()
        .filter_map(|event| match event {
            SessionEvent::Draft(draft) => Some((
                outputs_in(draft.body.as_deref().unwrap()),
                draft.came_late,
                draft.occurrence.time < cancelled_at,
            )),
            _ => None,
        })
        .filter(|(outputs, ..)| !outputs.is_empty())
        .collect();
    assert_eq!(
        outputs_with_their_time,
        [(vec!["Listening on 3000".to_owned()], false, true)]
    );
}
