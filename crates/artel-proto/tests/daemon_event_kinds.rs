use artel_proto::{ChoiceAboutFiles, Event, EventKind, Occurrence, UnverifiedJournalReason};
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
fn unverified_lines_that_an_earlier_arteld_named_in_foreign_lines_found_are_read() {
    assert_eq!(
        read_from(&json!({
            "type": "foreign_lines_found",
            "file": "2026-12-23.ledger",
            "foreign": 0,
            "returned": 0,
            "unverified": 12,
        })),
        EventKind::ForeignLinesFound {
            file: "2026-12-23.ledger".to_owned(),
            foreign: 0,
            returned: 0,
            lost: Vec::new(),
            unverified: Some(12),
        }
    );
}

#[test]
fn unverified_journal_found_carries_the_reason_and_the_number_of_lines() {
    for (reason, written_as) in [
        (UnverifiedJournalReason::RecordMissing, "record_missing"),
        (UnverifiedJournalReason::RecordDiffers, "record_differs"),
    ] {
        let json = written_and_read_back(EventKind::UnverifiedJournalFound { reason, lines: 12 });

        assert_eq!(
            kind_fields(&json),
            json!({"type": "unverified_journal_found", "reason": written_as, "lines": 12})
        );
    }
}

#[test]
fn unverified_journal_accepted_names_the_last_finding_it_closes() {
    let json = written_and_read_back(EventKind::UnverifiedJournalAccepted { found: 43 });

    assert_eq!(
        kind_fields(&json),
        json!({"type": "unverified_journal_accepted", "found": 43})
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
fn unaccepted_files_found_names_the_files_and_whose_processes_were_at_work() {
    let json = written_and_read_back(EventKind::UnacceptedFilesFound {
        files: vec![
            "/home/human/.config/artel/config.toml".to_owned(),
            "workflows/feature.toml".to_owned(),
        ],
        at_work: vec!["agent `claude` of task demo/1".to_owned()],
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "unaccepted_files_found",
            "files": ["/home/human/.config/artel/config.toml", "workflows/feature.toml"],
            "at_work": ["agent `claude` of task demo/1"],
        })
    );
}

#[test]
fn unaccepted_files_decided_carries_the_choice_and_both_revisions() {
    let accepted = written_and_read_back(EventKind::UnacceptedFilesDecided {
        choice: Some(ChoiceAboutFiles::Accept),
        revision_before: Some("0a1b2c3".to_owned()),
        revision_after: "4d5e6f7".to_owned(),
        rejected: None,
    });
    let reverted = written_and_read_back(EventKind::UnacceptedFilesDecided {
        choice: Some(ChoiceAboutFiles::Revert),
        revision_before: Some("0a1b2c3".to_owned()),
        revision_after: "0a1b2c3".to_owned(),
        rejected: Some("refs/artel/rejected/4096".to_owned()),
    });

    assert_eq!(
        kind_fields(&accepted),
        json!({
            "type": "unaccepted_files_decided",
            "choice": "accept",
            "revision_before": "0a1b2c3",
            "revision_after": "4d5e6f7",
        })
    );
    assert_eq!(
        kind_fields(&reverted),
        json!({
            "type": "unaccepted_files_decided",
            "choice": "revert",
            "revision_before": "0a1b2c3",
            "revision_after": "0a1b2c3",
            "rejected": "refs/artel/rejected/4096",
        })
    );
}

#[test]
fn unaccepted_files_decided_without_anything_accepted_before_have_no_revision_before() {
    let json = written_and_read_back(EventKind::UnacceptedFilesDecided {
        choice: Some(ChoiceAboutFiles::Accept),
        revision_before: None,
        revision_after: "4d5e6f7".to_owned(),
        rejected: None,
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "unaccepted_files_decided",
            "choice": "accept",
            "revision_after": "4d5e6f7",
        })
    );
}

#[test]
fn unaccepted_files_that_came_back_by_themselves_are_decided_without_a_choice() {
    let json = written_and_read_back(EventKind::UnacceptedFilesDecided {
        choice: None,
        revision_before: Some("0a1b2c3".to_owned()),
        revision_after: "0a1b2c3".to_owned(),
        rejected: None,
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "unaccepted_files_decided",
            "revision_before": "0a1b2c3",
            "revision_after": "0a1b2c3",
        })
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
        accepted_files_sha256: Some("60303ae2".to_owned()),
    });
    let of_the_shared_config = written_and_read_back(EventKind::SettingsChanged {
        shared_config_sha256: Some("9f86d081".to_owned()),
        accepted_files_sha256: Some("60303ae2".to_owned()),
    });

    assert_eq!(
        kind_fields(&inside_the_data_directory),
        json!({"type": "settings_changed", "accepted_files_sha256": "60303ae2"})
    );
    assert_eq!(
        kind_fields(&of_the_shared_config),
        json!({
            "type": "settings_changed",
            "shared_config_sha256": "9f86d081",
            "accepted_files_sha256": "60303ae2",
        })
    );
}

#[test]
fn settings_changed_of_an_arteld_that_did_not_describe_the_accepted_files_is_read() {
    assert_eq!(
        read_from(&json!({"type": "settings_changed", "shared_config_sha256": "9f86d081"})),
        EventKind::SettingsChanged {
            shared_config_sha256: Some("9f86d081".to_owned()),
            accepted_files_sha256: None,
        }
    );
}

#[test]
fn unknown_processes_found_name_the_processes() {
    let json = written_and_read_back(EventKind::UnknownProcessesFound {
        processes: vec!["unknown process 4242 (sleep)".to_owned()],
    });

    assert_eq!(
        kind_fields(&json),
        json!({
            "type": "unknown_processes_found",
            "processes": ["unknown process 4242 (sleep)"],
        })
    );
}

#[test]
fn daemon_stopped_carries_nothing_but_its_name() {
    let json = written_and_read_back(EventKind::DaemonStopped);

    assert_eq!(kind_fields(&json), json!({"type": "daemon_stopped"}));
}
