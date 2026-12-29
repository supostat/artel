use artel_proto::{Event, EventKind, Occurrence};
use jiff::Timestamp;
use serde_json::{Value, json};

fn written_and_read_back(kind: EventKind) -> Value {
    let time: Timestamp = "2026-12-23T18:45:00Z".parse().unwrap();
    let occurrence = Occurrence {
        config_revision: Some("0a1b2c3".to_owned()),
        ..Occurrence::new(time, kind)
    };
    let event = Event::new(3, "demo", occurrence, None);
    let json = serde_json::to_value(event.clone()).unwrap();
    let read_back: Event = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(read_back, event);
    json
}

fn kind_fields(json: &Value) -> Value {
    let mut fields = json.as_object().unwrap().clone();
    for envelope_field in ["v", "seq", "time", "project", "config_rev"] {
        fields.remove(envelope_field);
    }
    Value::Object(fields)
}

fn read_from(kind: &Value) -> EventKind {
    let mut fields = kind.as_object().unwrap().clone();
    fields.insert("v".to_owned(), json!(1));
    fields.insert("seq".to_owned(), json!(3));
    fields.insert("time".to_owned(), json!("2026-12-23T18:45:00Z"));
    fields.insert("project".to_owned(), json!("demo"));
    let event: Event = serde_json::from_value(Value::Object(fields)).unwrap();
    assert!(event.unknown_fields.is_empty(), "{event:?}");
    event.occurrence.kind
}

#[test]
fn daemon_started_says_that_this_arteld_keeps_a_ledger() {
    let json = written_and_read_back(EventKind::DaemonStarted { keeps_ledger: true });

    assert_eq!(
        kind_fields(&json),
        json!({"type": "daemon_started", "keeps_ledger": true})
    );
}

#[test]
fn daemon_started_of_an_arteld_without_a_ledger_is_read() {
    assert_eq!(
        read_from(&json!({"type": "daemon_started"})),
        EventKind::DaemonStarted {
            keeps_ledger: false
        }
    );
}

#[test]
fn foreign_lines_found_carries_the_file_the_counts_and_the_lost_events() {
    let json = written_and_read_back(EventKind::ForeignLinesFound {
        file: "2026-12-23.jsonl".to_owned(),
        foreign: 2,
        returned: 1,
        lost: vec![7, 9],
        unverified: None,
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "foreign_lines_found",
            "file": "2026-12-23.jsonl",
            "foreign": 2,
            "returned": 1,
            "lost": [7, 9],
        })
    );
}

#[test]
fn foreign_lines_found_names_the_unverified_lines_only_when_the_ledger_is_gone() {
    let json = written_and_read_back(EventKind::ForeignLinesFound {
        file: "2026-12-23.ledger".to_owned(),
        foreign: 0,
        returned: 0,
        lost: Vec::new(),
        unverified: Some(12),
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "foreign_lines_found",
            "file": "2026-12-23.ledger",
            "foreign": 0,
            "returned": 0,
            "unverified": 12,
        })
    );
}

#[test]
fn foreign_lines_seen_names_the_last_finding_the_human_has_looked_at() {
    let json = written_and_read_back(EventKind::ForeignLinesSeen { found: 43 });

    assert_eq!(
        kind_fields(&json),
        json!({"type": "foreign_lines_seen", "found": 43})
    );
}

#[test]
fn project_registered_carries_the_path_of_the_repository() {
    let json = written_and_read_back(EventKind::ProjectRegistered {
        path: "/work/demo".to_owned(),
    });

    assert_eq!(
        kind_fields(&json),
        json!({"type": "project_registered", "path": "/work/demo"})
    );
    assert_eq!(json["config_rev"], "0a1b2c3");
}

#[test]
fn settings_changed_names_the_shared_config_only_when_that_file_changed() {
    let inside_the_data_directory = written_and_read_back(EventKind::SettingsChanged {
        shared_config_sha256: None,
    });
    let of_the_shared_config = written_and_read_back(EventKind::SettingsChanged {
        shared_config_sha256: Some("9f86d081".to_owned()),
    });

    assert_eq!(
        kind_fields(&inside_the_data_directory),
        json!({"type": "settings_changed"})
    );
    assert_eq!(
        kind_fields(&of_the_shared_config),
        json!({"type": "settings_changed", "shared_config_sha256": "9f86d081"})
    );
}
