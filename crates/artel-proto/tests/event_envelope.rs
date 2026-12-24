use artel_proto::{
    AttentionReason, BodyReference, CopyScript, Event, EventKind, Occurrence, SCHEMA_VERSION,
};
use jiff::Timestamp;
use serde_json::{Value, json};

fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn fully_filled_event() -> Event {
    let occurrence = Occurrence {
        task: Some(7),
        step: Some("implement".to_owned()),
        role: Some("implement".to_owned()),
        agent: Some("claude".to_owned()),
        model: Some("fable".to_owned()),
        turn: Some(3),
        attempt: Some(2),
        duration_milliseconds: Some(1532),
        usage: Some(json!({ "input_tokens": 1200, "output_tokens": 340 })),
        config_revision: Some("0123abc".to_owned()),
        ..Occurrence::new(
            time("2026-12-23T18:45:00Z"),
            EventKind::JournalRepaired {
                file: "2026-12-23.jsonl".to_owned(),
                dropped_bytes: 17,
            },
        )
    };
    Event::new(
        42,
        "demo",
        occurrence,
        Some(BodyReference::new("2026-12-23/42.txt")),
    )
}

#[test]
fn schema_version_is_one() {
    assert_eq!(SCHEMA_VERSION, 1);
}

#[test]
fn new_event_carries_the_current_schema_version_in_v() {
    let event = Event::new(
        1,
        "demo",
        Occurrence::new(time("2026-12-23T18:45:00Z"), EventKind::AgentMessage),
        None,
    );

    let json = serde_json::to_value(&event).unwrap();

    assert_eq!(event.schema_version, SCHEMA_VERSION);
    assert_eq!(json["v"], json!(1));
}

#[test]
fn envelope_and_kind_fields_are_written_flat_with_the_kind_in_type() {
    let json = serde_json::to_value(fully_filled_event()).unwrap();

    assert_eq!(
        json,
        json!({
            "v": 1,
            "seq": 42,
            "time": "2026-12-23T18:45:00Z",
            "project": "demo",
            "task": 7,
            "step": "implement",
            "role": "implement",
            "agent": "claude",
            "model": "fable",
            "turn": 3,
            "attempt": 2,
            "duration": 1532,
            "usage": { "input_tokens": 1200, "output_tokens": 340 },
            "config_rev": "0123abc",
            "body": "2026-12-23/42.txt",
            "type": "journal_repaired",
            "file": "2026-12-23.jsonl",
            "dropped_bytes": 17
        })
    );
}

#[test]
fn absent_optional_fields_are_not_written() {
    let event = Event::new(
        1,
        "demo",
        Occurrence::new(time("2026-12-23T18:45:00Z"), EventKind::AgentMessage),
        None,
    );

    let json = serde_json::to_value(&event).unwrap();

    assert_eq!(
        json,
        json!({
            "v": 1,
            "seq": 1,
            "time": "2026-12-23T18:45:00Z",
            "project": "demo",
            "type": "agent_message"
        })
    );
}

#[test]
fn event_survives_a_serialization_round_trip() {
    let event = fully_filled_event();

    let line = serde_json::to_string(&event).unwrap();
    let read_back: Event = serde_json::from_str(&line).unwrap();

    assert_eq!(read_back, event);
    assert!(read_back.unknown_fields.is_empty());
}

#[test]
fn unknown_fields_survive_reading_and_rewriting() {
    let written_by_a_later_version = json!({
        "v": 1,
        "seq": 5,
        "time": "2026-12-23T18:45:00Z",
        "project": "demo",
        "turn": 2,
        "type": "journal_repaired",
        "file": "2026-12-23.jsonl",
        "dropped_bytes": 9,
        "repaired_by": "arteld 0.9",
        "context_window": { "used": 1200, "limit": 200000 }
    });

    let event: Event = serde_json::from_value(written_by_a_later_version.clone()).unwrap();
    let rewritten = serde_json::to_value(&event).unwrap();

    assert_eq!(
        event.occurrence.kind,
        EventKind::JournalRepaired {
            file: "2026-12-23.jsonl".to_owned(),
            dropped_bytes: 9,
        }
    );
    assert_eq!(event.occurrence.turn, Some(2));
    assert_eq!(
        Value::Object(event.unknown_fields),
        json!({
            "repaired_by": "arteld 0.9",
            "context_window": { "used": 1200, "limit": 200000 }
        })
    );
    assert_eq!(rewritten, written_by_a_later_version);
}

#[test]
fn unknown_kind_survives_reading_and_rewriting_with_its_own_fields() {
    let written_by_a_later_version = json!({
        "v": 1,
        "seq": 6,
        "time": "2026-12-23T18:45:00Z",
        "project": "demo",
        "task": 3,
        "type": "memory_note_accepted",
        "note": "notes/retry-budget.md",
        "reviewers": ["human"]
    });

    let event: Event = serde_json::from_value(written_by_a_later_version.clone()).unwrap();
    let rewritten = serde_json::to_value(&event).unwrap();

    assert_eq!(event.occurrence.kind, EventKind::Unrecognized);
    assert_eq!(event.sequence_number, 6);
    assert_eq!(event.occurrence.task, Some(3));
    assert_eq!(
        Value::Object(event.unknown_fields),
        json!({
            "type": "memory_note_accepted",
            "note": "notes/retry-budget.md",
            "reviewers": ["human"]
        })
    );
    assert_eq!(rewritten, written_by_a_later_version);
}

#[test]
fn later_schema_version_survives_reading_and_rewriting() {
    let written_by_a_later_version = json!({
        "v": 2,
        "seq": 8,
        "time": "2026-12-23T18:45:00Z",
        "project": "demo",
        "type": "agent_message"
    });

    let event: Event = serde_json::from_value(written_by_a_later_version.clone()).unwrap();

    assert_eq!(event.schema_version, 2);
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        written_by_a_later_version
    );
}

#[test]
fn known_kind_without_its_field_is_rejected() {
    let journal_repaired_without_file = json!({
        "v": 1,
        "seq": 7,
        "time": "2026-12-23T18:45:00Z",
        "project": "demo",
        "type": "journal_repaired",
        "dropped_bytes": 9
    });

    let outcome = serde_json::from_value::<Event>(journal_repaired_without_file);

    assert!(outcome.unwrap_err().to_string().contains("file"));
}

#[test]
fn event_without_a_kind_is_rejected() {
    let event_without_type = json!({
        "v": 1,
        "seq": 7,
        "time": "2026-12-23T18:45:00Z",
        "project": "demo"
    });

    let outcome = serde_json::from_value::<Event>(event_without_type);

    assert!(outcome.unwrap_err().to_string().contains("type"));
}

#[test]
fn kinds_and_fields_about_time_limits_survive_a_serialization_round_trip() {
    for (kind, written) in [
        (EventKind::TurnTimedOut, json!({ "type": "turn_timed_out" })),
        (
            EventKind::AttentionRaised {
                reason: AttentionReason::TurnTimedOut,
            },
            json!({ "type": "attention_raised", "reason": "turn_timed_out" }),
        ),
        (
            EventKind::AttentionRaised {
                reason: AttentionReason::TurnsKeepFailing,
            },
            json!({ "type": "attention_raised", "reason": "turns_keep_failing" }),
        ),
        (
            EventKind::GateCommandFinished {
                command: "cargo test".to_owned(),
                exit_code: None,
                timed_out: true,
            },
            json!({ "type": "gate_command_finished", "command": "cargo test", "timed_out": true }),
        ),
        (
            EventKind::CopyScriptFinished {
                script: CopyScript::Teardown,
                exit_code: None,
                timed_out: true,
            },
            json!({ "type": "copy_script_finished", "script": "teardown", "timed_out": true }),
        ),
    ] {
        let event = Event::new(
            9,
            "demo",
            Occurrence {
                task: Some(3),
                turn: Some(2),
                ..Occurrence::new(time("2026-12-24T12:00:00Z"), kind)
            },
            None,
        );

        let json = serde_json::to_value(&event).unwrap();
        let read_back: Event = serde_json::from_value(json.clone()).unwrap();

        for (field, value) in written.as_object().unwrap() {
            assert_eq!(&json[field], value);
        }
        assert_eq!(read_back, event);
        assert!(read_back.unknown_fields.is_empty());
    }
}

#[test]
fn command_written_before_the_time_limits_is_read_as_one_that_kept_its_limit() {
    for (written_earlier, kind) in [
        (
            json!({
                "v": 1,
                "seq": 9,
                "time": "2026-12-23T18:45:00Z",
                "project": "demo",
                "type": "gate_command_finished",
                "command": "cargo test",
                "exit_code": 101
            }),
            EventKind::GateCommandFinished {
                command: "cargo test".to_owned(),
                exit_code: Some(101),
                timed_out: false,
            },
        ),
        (
            json!({
                "v": 1,
                "seq": 10,
                "time": "2026-12-23T18:45:00Z",
                "project": "demo",
                "type": "copy_script_finished",
                "script": "setup"
            }),
            EventKind::CopyScriptFinished {
                script: CopyScript::Setup,
                exit_code: None,
                timed_out: false,
            },
        ),
    ] {
        let event: Event = serde_json::from_value(written_earlier.clone()).unwrap();

        assert_eq!(event.occurrence.kind, kind);
        assert_eq!(serde_json::to_value(&event).unwrap(), written_earlier);
    }
}
