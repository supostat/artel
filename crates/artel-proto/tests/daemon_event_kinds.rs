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
