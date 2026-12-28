use artel_proto::{
    ListedCopy, ListedGateTally, ListedMessage, MessageDelivery, Operation, QueueEdit, QueueRemove,
    Request, SessionSend, SessionSetMode, StatsGates, StepMode, TaskAddress, TaskOutcome,
    WorktreeList, WorktreeRemove,
};
use jiff::Timestamp;
use serde_json::{Value, json};

const INVALID_PARAMS: i64 = -32602;

fn request_line(method: &str, params: &Value) -> String {
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string()
}

#[test]
fn every_dialogue_operation_is_one_json_rpc_line_and_reads_back() {
    let operations_and_frames = [
        (
            Operation::SessionSend(SessionSend {
                project: "demo".to_owned(),
                task: 1,
                text: "Keep the cursor per subscriber".to_owned(),
                delivery: MessageDelivery::AfterTurn,
            }),
            "session.send",
            json!({
                "project": "demo",
                "task": 1,
                "text": "Keep the cursor per subscriber",
                "delivery": "after_turn",
            }),
        ),
        (
            Operation::SessionSend(SessionSend {
                project: "demo".to_owned(),
                task: 1,
                text: "Stop, the plan changed".to_owned(),
                delivery: MessageDelivery::Now,
            }),
            "session.send",
            json!({
                "project": "demo",
                "task": 1,
                "text": "Stop, the plan changed",
                "delivery": "now",
            }),
        ),
        (
            Operation::SessionSetMode(SessionSetMode {
                project: "demo".to_owned(),
                task: 1,
                mode: StepMode::Dialog,
            }),
            "session.set_mode",
            json!({"project": "demo", "task": 1, "mode": "dialog"}),
        ),
        (
            Operation::QueueList(TaskAddress {
                project: "demo".to_owned(),
                task: 1,
            }),
            "queue.list",
            json!({"project": "demo", "task": 1}),
        ),
        (
            Operation::QueueEdit(QueueEdit {
                project: "demo".to_owned(),
                task: 1,
                message: 31,
                text: "Keep one cursor per subscriber".to_owned(),
            }),
            "queue.edit",
            json!({
                "project": "demo",
                "task": 1,
                "message": 31,
                "text": "Keep one cursor per subscriber",
            }),
        ),
        (
            Operation::QueueRemove(QueueRemove {
                project: "demo".to_owned(),
                task: 1,
                message: 31,
            }),
            "queue.remove",
            json!({"project": "demo", "task": 1, "message": 31}),
        ),
        (
            Operation::StatsGates(StatsGates {
                only_project: Some("demo".to_owned()),
            }),
            "stats.gates",
            json!({"only_project": "demo"}),
        ),
        (
            Operation::WorktreeList(WorktreeList {
                project: "demo".to_owned(),
            }),
            "worktree.list",
            json!({"project": "demo"}),
        ),
        (
            Operation::WorktreeRemove(WorktreeRemove {
                project: "demo".to_owned(),
                task: 1,
                discard_uncommitted_changes: true,
            }),
            "worktree.remove",
            json!({"project": "demo", "task": 1, "discard_uncommitted_changes": true}),
        ),
    ];

    for (operation, method, params) in operations_and_frames {
        let request = Request { id: 7, operation };
        let line = request.to_line().unwrap();

        assert!(!line.contains('\n'), "a frame takes exactly one line");
        assert_eq!(
            serde_json::from_str::<Value>(&line).unwrap(),
            json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
        );
        assert_eq!(Request::from_line(&line).unwrap(), request);
    }
}

#[test]
fn gate_statistics_without_params_cover_every_project() {
    let request = Request::from_line(r#"{"jsonrpc":"2.0","id":1,"method":"stats.gates"}"#).unwrap();

    assert_eq!(
        request.operation,
        Operation::StatsGates(StatsGates::default())
    );
}

#[test]
fn a_copy_is_removed_with_its_uncommitted_changes_only_when_that_is_said() {
    let request = Request::from_line(&request_line(
        "worktree.remove",
        &json!({"project": "demo", "task": 1}),
    ))
    .unwrap();

    assert_eq!(
        request.operation,
        Operation::WorktreeRemove(WorktreeRemove {
            project: "demo".to_owned(),
            task: 1,
            discard_uncommitted_changes: false,
        })
    );
}

#[test]
fn params_with_an_unknown_field_or_an_unknown_delivery_are_refused() {
    let refused_lines = [
        request_line(
            "session.send",
            &json!({"project": "demo", "task": 1, "text": "Go on", "delivery": "later"}),
        ),
        request_line(
            "session.send",
            &json!({"project": "demo", "task": 1, "text": "Go on"}),
        ),
        request_line(
            "session.set_mode",
            &json!({"project": "demo", "task": 1, "mode": "manual"}),
        ),
        request_line(
            "queue.remove",
            &json!({"project": "demo", "task": 1, "message": 31, "text": "Go on"}),
        ),
        request_line("stats.gates", &json!({"project": "demo"})),
        request_line("worktree.list", &json!({})),
        request_line(
            "worktree.remove",
            &json!({"project": "demo", "task": 1, "force": true}),
        ),
    ];

    for line in refused_lines {
        let refusal = Request::from_line(&line).unwrap_err();

        assert_eq!(refusal.id, Some(7), "line: {line}");
        assert_eq!(
            refusal.outcome.unwrap_err().code,
            INVALID_PARAMS,
            "line: {line}"
        );
    }
}

#[test]
fn a_listed_message_carries_its_number_delivery_and_text() {
    let listed = ListedMessage {
        number: 31,
        delivery: MessageDelivery::Now,
        text: "Stop, the plan changed".to_owned(),
    };

    let written = serde_json::to_value(&listed).unwrap();

    assert_eq!(
        written,
        json!({"number": 31, "delivery": "now", "text": "Stop, the plan changed"})
    );
    assert_eq!(
        serde_json::from_value::<ListedMessage>(written).unwrap(),
        listed
    );
}

#[test]
fn a_gate_tally_names_the_agent_the_role_and_five_counts() {
    let listed = ListedGateTally {
        agent: "scripted".to_owned(),
        role: "implement".to_owned(),
        visits: 3,
        passed_first_attempt: 2,
        attempts: 5,
        turns: 9,
        ceiling_stops: 1,
    };

    let written = serde_json::to_value(&listed).unwrap();

    assert_eq!(
        written,
        json!({
            "agent": "scripted",
            "role": "implement",
            "visits": 3,
            "passed_first_attempt": 2,
            "attempts": 5,
            "turns": 9,
            "ceiling_stops": 1,
        })
    );
    assert_eq!(
        serde_json::from_value::<ListedGateTally>(written).unwrap(),
        listed
    );
}

#[test]
fn a_listed_copy_leaves_out_what_it_does_not_have() {
    let copy_of_a_closed_task = ListedCopy {
        project: "demo".to_owned(),
        task: 1,
        directory: "/copies/demo-1".to_owned(),
        branch: Some("task/1-add-the-cursor".to_owned()),
        uncommitted_changes: true,
        outcome: Some(TaskOutcome::Done),
        removal_date: None,
        kept_because: None,
    };
    let copy_of_an_open_task_off_its_branch = ListedCopy {
        project: "demo".to_owned(),
        task: 2,
        directory: "/copies/demo-2".to_owned(),
        branch: None,
        uncommitted_changes: false,
        outcome: None,
        removal_date: None,
        kept_because: None,
    };

    assert_eq!(
        serde_json::to_value(&copy_of_a_closed_task).unwrap(),
        json!({
            "project": "demo",
            "task": 1,
            "directory": "/copies/demo-1",
            "branch": "task/1-add-the-cursor",
            "uncommitted_changes": true,
            "outcome": "done",
        })
    );
    assert_eq!(
        serde_json::to_value(&copy_of_an_open_task_off_its_branch).unwrap(),
        json!({
            "project": "demo",
            "task": 2,
            "directory": "/copies/demo-2",
            "uncommitted_changes": false,
        })
    );
}

#[test]
fn a_listed_copy_with_a_term_names_the_date_of_its_removal_and_what_keeps_it() {
    let removal_date: Timestamp = "2026-12-30T10:00:00Z".parse().unwrap();
    let kept_copy = ListedCopy {
        project: "demo".to_owned(),
        task: 1,
        directory: "/copies/demo-1".to_owned(),
        branch: Some("task/1-add-the-cursor".to_owned()),
        uncommitted_changes: false,
        outcome: Some(TaskOutcome::Abandoned),
        removal_date: Some(removal_date),
        kept_because: Some("the working copy is locked with `git worktree lock`".to_owned()),
    };
    let frame = json!({
        "project": "demo",
        "task": 1,
        "directory": "/copies/demo-1",
        "branch": "task/1-add-the-cursor",
        "uncommitted_changes": false,
        "outcome": "abandoned",
        "removal_date": "2026-12-30T10:00:00Z",
        "kept_because": "the working copy is locked with `git worktree lock`",
    });

    assert_eq!(serde_json::to_value(&kept_copy).unwrap(), frame);
    assert_eq!(
        serde_json::from_value::<ListedCopy>(frame).unwrap(),
        kept_copy
    );
}

#[test]
fn a_listed_copy_of_an_earlier_daemon_has_neither_a_date_nor_a_reason() {
    let frame_of_an_earlier_daemon = json!({
        "project": "demo",
        "task": 1,
        "directory": "/copies/demo-1",
        "branch": "task/1-add-the-cursor",
        "uncommitted_changes": true,
        "outcome": "done",
    });

    let listed: ListedCopy = serde_json::from_value(frame_of_an_earlier_daemon).unwrap();

    assert_eq!((listed.removal_date, listed.kept_because), (None, None));
}
