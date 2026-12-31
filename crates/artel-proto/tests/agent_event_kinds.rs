use artel_proto::{Event, EventKind, Occurrence, TaskAddress};
use jiff::Timestamp;
use serde_json::{Value, json};

fn event_of_task_seven(kind: EventKind) -> Event {
    let time: Timestamp = "2026-12-23T18:45:00Z".parse().unwrap();
    let occurrence = Occurrence {
        task: Some(7),
        ..Occurrence::new(time, kind)
    };
    Event::new(42, "demo", occurrence, None)
}

fn written_and_read_back(kind: EventKind) -> Value {
    let event = event_of_task_seven(kind);
    let json = serde_json::to_value(event.clone()).unwrap();
    let read_back: Event = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(read_back, event);
    json
}

fn kind_fields(json: &Value) -> Value {
    let mut fields = json.as_object().unwrap().clone();
    for envelope_field in ["v", "seq", "time", "project", "task"] {
        fields.remove(envelope_field);
    }
    Value::Object(fields)
}

#[test]
fn agent_started_carries_the_pid_and_the_start_time_of_the_process() {
    let json = written_and_read_back(EventKind::AgentStarted {
        pid: 4242,
        started_at: "2026-12-23T18:44:58Z".parse().unwrap(),
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "agent_started",
            "pid": 4242,
            "started_at": "2026-12-23T18:44:58Z",
        })
    );
}

#[test]
fn agent_keeper_lost_carries_the_keeper_and_the_task_it_worked_for() {
    let json = written_and_read_back(EventKind::AgentKeeperLost {
        pid: 4242,
        started_at: "2026-12-23T18:44:58Z".parse().unwrap(),
        kept_task: TaskAddress {
            project: "web".to_owned(),
            task: 1,
        },
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "agent_keeper_lost",
            "pid": 4242,
            "started_at": "2026-12-23T18:44:58Z",
            "kept_task": {"project": "web", "task": 1},
        })
    );
}

#[test]
fn agent_capabilities_carry_session_loading_mcp_transports_and_modes() {
    let json = written_and_read_back(EventKind::AgentCapabilities {
        load_session: true,
        mcp_http: true,
        mcp_sse: false,
        modes: vec!["ask".to_owned(), "code".to_owned()],
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "agent_capabilities",
            "load_session": true,
            "mcp_http": true,
            "mcp_sse": false,
            "modes": ["ask", "code"],
        })
    );
}

#[test]
fn permission_mode_set_carries_the_mode() {
    let json = written_and_read_back(EventKind::PermissionModeSet {
        mode: "default".to_owned(),
    });

    assert_eq!(
        kind_fields(&json),
        json!({ "type": "permission_mode_set", "mode": "default" })
    );
}

#[test]
fn permission_mode_changed_carries_the_mode_left_and_the_mode_taken() {
    let from_a_known_mode = written_and_read_back(EventKind::PermissionModeChanged {
        from: Some("default".to_owned()),
        to: "auto".to_owned(),
    });
    let from_a_mode_never_declared = written_and_read_back(EventKind::PermissionModeChanged {
        from: None,
        to: "auto".to_owned(),
    });

    assert_eq!(
        kind_fields(&from_a_known_mode),
        json!({ "type": "permission_mode_changed", "from": "default", "to": "auto" })
    );
    assert_eq!(
        kind_fields(&from_a_mode_never_declared),
        json!({ "type": "permission_mode_changed", "to": "auto" })
    );
}

#[test]
fn agent_rejected_engagement_failed_and_session_loaded_carry_their_own_fields() {
    let kinds_and_fields = [
        (
            EventKind::AgentRejected {
                reason: "program `claude-acp` was not found".to_owned(),
            },
            json!({
                "type": "agent_rejected",
                "reason": "program `claude-acp` was not found",
            }),
        ),
        (
            EventKind::EngagementFailed {
                reason: "no agent of role `implement` could be engaged".to_owned(),
                next_turn_at: None,
            },
            json!({
                "type": "engagement_failed",
                "reason": "no agent of role `implement` could be engaged",
            }),
        ),
        (
            EventKind::EngagementFailed {
                reason: "no agent of role `implement` could be engaged".to_owned(),
                next_turn_at: Some("2026-12-23T18:45:30Z".parse().unwrap()),
            },
            json!({
                "type": "engagement_failed",
                "reason": "no agent of role `implement` could be engaged",
                "next_turn_at": "2026-12-23T18:45:30Z",
            }),
        ),
        (
            EventKind::SessionLoaded {
                session: "session-3".to_owned(),
            },
            json!({ "type": "session_loaded", "session": "session-3" }),
        ),
    ];

    for (kind, fields) in kinds_and_fields {
        let json = written_and_read_back(kind);

        assert_eq!(kind_fields(&json), fields);
    }
}

#[test]
fn tool_call_carries_what_the_agent_reported_and_omits_the_rest() {
    let reported_whole = written_and_read_back(EventKind::ToolCall {
        call: "call-1".to_owned(),
        title: Some("Edit notes.txt".to_owned()),
        kind: Some("edit".to_owned()),
        status: Some("completed".to_owned()),
    });
    let status_alone = written_and_read_back(EventKind::ToolCall {
        call: "call-1".to_owned(),
        title: None,
        kind: None,
        status: Some("failed".to_owned()),
    });

    assert_eq!(
        kind_fields(&reported_whole),
        json!({
            "type": "tool_call",
            "call": "call-1",
            "title": "Edit notes.txt",
            "kind": "edit",
            "status": "completed",
        })
    );
    assert_eq!(
        kind_fields(&status_alone),
        json!({ "type": "tool_call", "call": "call-1", "status": "failed" })
    );
}
