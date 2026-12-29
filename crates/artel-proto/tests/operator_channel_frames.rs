use std::collections::BTreeMap;
use std::path::PathBuf;

use artel_proto::{
    AgentReach, DaemonFrame, Event, EventKind, EventsSubscribe, Hello, KnownCapabilities,
    ListedAgent, Occurrence, Operation, PROTOCOL_VERSION, ProjectAdd, Request, Response,
    ResponseError,
};
use serde_json::{Value, json};

fn line_as_json(line: &str) -> Value {
    assert!(!line.contains('\n'), "a frame takes exactly one line");
    serde_json::from_str(line).unwrap()
}

fn refusal_of(line: &str) -> (Option<u64>, i64) {
    let refusal = Request::from_line(line).unwrap_err();
    (refusal.id, refusal.outcome.unwrap_err().code)
}

#[test]
fn the_protocol_version_is_one() {
    assert_eq!(PROTOCOL_VERSION, 1);
}

#[test]
fn every_operation_is_one_json_rpc_line_and_reads_back() {
    let operations_and_lines = [
        (
            Operation::Hello(Hello {
                protocol_version: 1,
            }),
            json!({"jsonrpc": "2.0", "id": 7, "method": "hello", "params": {"protocol_version": 1}}),
        ),
        (
            Operation::ProjectAdd(ProjectAdd {
                name: "demo".to_owned(),
                path: PathBuf::from("/work/demo"),
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "project.add",
                "params": {"name": "demo", "path": "/work/demo"},
            }),
        ),
        (
            Operation::ProjectList,
            json!({"jsonrpc": "2.0", "id": 7, "method": "project.list"}),
        ),
        (
            Operation::AgentList,
            json!({"jsonrpc": "2.0", "id": 7, "method": "agent.list"}),
        ),
        (
            Operation::EventsSubscribe(EventsSubscribe {
                only_project: Some("demo".to_owned()),
                last_seen_sequence_numbers: BTreeMap::from([("demo".to_owned(), 12)]),
            }),
            json!({
                "jsonrpc": "2.0",
                "id": 7,
                "method": "events.subscribe",
                "params": {"only_project": "demo", "last_seen_sequence_numbers": {"demo": 12}},
            }),
        ),
    ];

    for (operation, expected_line) in operations_and_lines {
        let request = Request { id: 7, operation };
        let line = request.to_line().unwrap();

        assert_eq!(line_as_json(&line), expected_line);
        assert_eq!(Request::from_line(&line).unwrap(), request);
    }
}

#[test]
fn a_subscription_without_params_covers_every_project_from_the_start() {
    let request =
        Request::from_line(r#"{"jsonrpc":"2.0","id":1,"method":"events.subscribe","params":{}}"#)
            .unwrap();

    assert_eq!(
        request.operation,
        Operation::EventsSubscribe(EventsSubscribe::default())
    );
}

#[test]
fn a_line_that_is_not_a_request_is_refused_with_the_code_of_its_fault() {
    assert_eq!(refusal_of("not json"), (None, ResponseError::PARSE_ERROR));
    assert_eq!(
        refusal_of(r#"{"jsonrpc":"1.0","id":4,"method":"project.list"}"#),
        (Some(4), ResponseError::INVALID_REQUEST)
    );
    assert_eq!(
        refusal_of(r#"{"jsonrpc":"2.0","id":4}"#),
        (Some(4), ResponseError::INVALID_REQUEST)
    );
    assert_eq!(
        refusal_of(r#"{"jsonrpc":"2.0","id":4,"method":"project.fly"}"#),
        (Some(4), ResponseError::METHOD_NOT_FOUND)
    );
    assert_eq!(
        refusal_of(r#"{"jsonrpc":"2.0","id":4,"method":"hello","params":{"version":1}}"#),
        (Some(4), ResponseError::INVALID_PARAMS)
    );
    assert_eq!(
        refusal_of(r#"{"jsonrpc":"2.0","id":4,"method":"project.list","params":{"name":"demo"}}"#),
        (Some(4), ResponseError::INVALID_PARAMS)
    );
}

#[test]
fn a_response_carries_either_a_result_or_an_error() {
    let success = Response::success(3, json!({"protocol_version": 1}));
    let failure = Response::failure(Some(3), ResponseError::refused("project `demo` is taken"));

    let success_line = DaemonFrame::Response(success.clone()).to_line().unwrap();
    let failure_line = DaemonFrame::Response(failure.clone()).to_line().unwrap();

    assert_eq!(
        line_as_json(&success_line),
        json!({"jsonrpc": "2.0", "id": 3, "result": {"protocol_version": 1}})
    );
    assert_eq!(
        line_as_json(&failure_line),
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "error": {"code": -32000, "message": "project `demo` is taken"},
        })
    );
    assert_eq!(
        DaemonFrame::from_line(&success_line).unwrap(),
        DaemonFrame::Response(success)
    );
    assert_eq!(
        DaemonFrame::from_line(&failure_line).unwrap(),
        DaemonFrame::Response(failure)
    );
}

#[test]
fn an_event_travels_as_a_notification_with_the_event_of_the_journal_inside() {
    let occurrence = Occurrence {
        config_revision: Some("0a1b2c3".to_owned()),
        ..Occurrence::new(
            "2026-12-23T18:45:00Z".parse().unwrap(),
            EventKind::DaemonStarted { keeps_ledger: true },
        )
    };
    let event = Event::new(5, "demo", occurrence, None);

    let line = DaemonFrame::Event(Box::new(event.clone()))
        .to_line()
        .unwrap();

    assert_eq!(
        line_as_json(&line),
        json!({
            "jsonrpc": "2.0",
            "method": "events.event",
            "params": serde_json::to_value(&event).unwrap(),
        })
    );
    assert_eq!(
        DaemonFrame::from_line(&line).unwrap(),
        DaemonFrame::Event(Box::new(event))
    );
}

#[test]
fn a_notification_of_another_method_is_not_a_frame_of_the_daemon() {
    let unread = DaemonFrame::from_line(r#"{"jsonrpc":"2.0","method":"tasks.task","params":{}}"#);

    assert!(unread.is_err());
}

#[test]
fn a_listed_agent_shows_how_it_is_reached_and_what_it_last_declared() {
    let acp_agent = ListedAgent {
        name: "claude".to_owned(),
        model: Some("opus".to_owned()),
        reach: AgentReach::Acp {
            command: vec!["claude-acp".to_owned(), "--stdio".to_owned()],
            env: vec!["HOME".to_owned()],
        },
        capabilities: Some(KnownCapabilities {
            declared_at: "2026-12-23T18:45:00Z".parse().unwrap(),
            load_session: true,
            mcp_http: true,
            mcp_sse: false,
            modes: vec!["code".to_owned()],
        }),
    };
    let model_agent = ListedAgent {
        name: "local-small".to_owned(),
        model: None,
        reach: AgentReach::Model {
            endpoint: "http://localhost:11434".to_owned(),
            key_env: None,
        },
        capabilities: None,
    };

    let acp_json = serde_json::to_value(&acp_agent).unwrap();
    let model_json = serde_json::to_value(&model_agent).unwrap();

    assert_eq!(
        acp_json,
        json!({
            "name": "claude",
            "model": "opus",
            "kind": "acp",
            "command": ["claude-acp", "--stdio"],
            "env": ["HOME"],
            "capabilities": {
                "declared_at": "2026-12-23T18:45:00Z",
                "load_session": true,
                "mcp_http": true,
                "mcp_sse": false,
                "modes": ["code"],
            },
        })
    );
    assert_eq!(
        model_json,
        json!({
            "name": "local-small",
            "kind": "model",
            "endpoint": "http://localhost:11434",
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedAgent>(acp_json).unwrap(),
        acp_agent
    );
    assert_eq!(
        serde_json::from_value::<ListedAgent>(model_json).unwrap(),
        model_agent
    );
}
