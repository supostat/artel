use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use artel_core::data_directory::{DataDirectory, ProjectDirectory};
use artel_core::journal::{Journal, JournalError};
use artel_proto::{BodyReference, Event, EventKind, Occurrence, SCHEMA_VERSION};
use jiff::Timestamp;
use tempfile::TempDir;

struct ProjectOnDisk {
    _temporary_directory: TempDir,
    directory: ProjectDirectory,
}

impl ProjectOnDisk {
    fn create() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let data_directory = DataDirectory::initialize(temporary_directory.path()).unwrap();
        Self {
            directory: data_directory.project_directory("demo").unwrap(),
            _temporary_directory: temporary_directory,
        }
    }

    fn open_journal_at(&self, opened_at: &str) -> Journal {
        Journal::open(&self.directory, time(opened_at)).unwrap()
    }

    fn day_file(&self, day: &str) -> PathBuf {
        self.directory
            .journal_directory()
            .join(format!("{day}.jsonl"))
    }

    fn day_file_names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.directory.journal_directory())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

fn time(text: &str) -> Timestamp {
    text.parse().unwrap()
}

fn agent_message_at(text: &str) -> Occurrence {
    Occurrence::new(time(text), EventKind::AgentMessage)
}

fn sequence_numbers(events: &[Event]) -> Vec<u64> {
    events.iter().map(|event| event.sequence_number).collect()
}

fn append_agent_messages(journal: &mut Journal, times: &[&str]) -> Vec<u64> {
    times
        .iter()
        .map(|time| {
            journal
                .append(agent_message_at(time))
                .unwrap()
                .sequence_number
        })
        .collect()
}

#[test]
fn sequence_numbers_start_at_one_and_have_no_gaps() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");

    let appended = append_agent_messages(
        &mut journal,
        &[
            "2026-12-23T10:00:00Z",
            "2026-12-23T10:00:01Z",
            "2026-12-24T10:00:00Z",
            "2026-12-24T10:00:01Z",
            "2026-12-26T10:00:00Z",
        ],
    );

    assert_eq!(appended, [1, 2, 3, 4, 5]);
    assert_eq!(
        sequence_numbers(&journal.read_after(0).unwrap()),
        [1, 2, 3, 4, 5]
    );
}

#[test]
fn sequence_numbers_continue_after_reopening() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(
        &mut journal,
        &["2026-12-23T10:00:00Z", "2026-12-24T10:00:00Z"],
    );
    drop(journal);

    let mut reopened = project.open_journal_at("2026-12-25T09:00:00Z");
    let appended = append_agent_messages(&mut reopened, &["2026-12-25T10:00:00Z"]);

    assert_eq!(appended, [3]);
    assert_eq!(
        sequence_numbers(&reopened.read_after(0).unwrap()),
        [1, 2, 3]
    );
}

#[test]
fn appended_event_carries_the_project_and_the_schema_version() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");

    let event = journal
        .append(Occurrence {
            task: Some(4),
            turn: Some(2),
            ..agent_message_at("2026-12-23T10:00:00Z")
        })
        .unwrap();

    assert_eq!(event.project, "demo");
    assert_eq!(event.schema_version, SCHEMA_VERSION);
    assert_eq!(event.occurrence.task, Some(4));
    assert_eq!(event.occurrence.turn, Some(2));
    assert_eq!(journal.read_after(0).unwrap(), [event]);
}

#[test]
fn events_are_written_to_files_named_by_their_utc_day() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");

    append_agent_messages(
        &mut journal,
        &[
            "2026-12-23T23:59:59Z",
            "2026-12-24T02:30:00+03:00",
            "2026-12-24T00:00:00Z",
        ],
    );

    assert_eq!(
        project.day_file_names(),
        ["2026-12-23.jsonl", "2026-12-24.jsonl"]
    );
    assert_eq!(
        fs::read_to_string(project.day_file("2026-12-23"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    assert_eq!(
        fs::read_to_string(project.day_file("2026-12-24"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn day_files_are_only_appended_to() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(&mut journal, &["2026-12-23T10:00:00Z"]);
    let content_after_the_first_event = fs::read_to_string(project.day_file("2026-12-23")).unwrap();

    append_agent_messages(&mut journal, &["2026-12-23T11:00:00Z"]);
    drop(journal);
    let mut reopened = project.open_journal_at("2026-12-23T12:00:00Z");
    append_agent_messages(&mut reopened, &["2026-12-23T13:00:00Z"]);

    let content_after_three_events = fs::read_to_string(project.day_file("2026-12-23")).unwrap();
    assert!(content_after_three_events.starts_with(&content_after_the_first_event));
    assert_eq!(content_after_three_events.lines().count(), 3);
}

#[test]
fn event_dated_before_the_last_day_goes_to_the_last_day_file() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");

    append_agent_messages(
        &mut journal,
        &["2026-12-24T10:00:00Z", "2026-12-23T22:00:00Z"],
    );

    assert_eq!(project.day_file_names(), ["2026-12-24.jsonl"]);
    assert_eq!(sequence_numbers(&journal.read_after(0).unwrap()), [1, 2]);
}

#[test]
fn reading_after_a_cursor_crosses_day_boundaries() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(
        &mut journal,
        &[
            "2026-12-23T10:00:00Z",
            "2026-12-23T11:00:00Z",
            "2026-12-24T10:00:00Z",
            "2026-12-24T11:00:00Z",
            "2026-12-26T10:00:00Z",
        ],
    );

    assert_eq!(
        sequence_numbers(&journal.read_after(1).unwrap()),
        [2, 3, 4, 5]
    );
    assert_eq!(sequence_numbers(&journal.read_after(2).unwrap()), [3, 4, 5]);
    assert_eq!(sequence_numbers(&journal.read_after(4).unwrap()), [5]);
    assert!(journal.read_after(5).unwrap().is_empty());
    assert!(journal.read_after(u64::MAX).unwrap().is_empty());
}

#[test]
fn torn_last_line_is_dropped_on_open_with_a_journal_repaired_event() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(
        &mut journal,
        &["2026-12-23T10:00:00Z", "2026-12-23T11:00:00Z"],
    );
    drop(journal);
    let content_before_the_crash = fs::read_to_string(project.day_file("2026-12-23")).unwrap();
    let torn_line = r#"{"project":"demo","seq":3,"time":"2026-12-2"#;
    OpenOptions::new()
        .append(true)
        .open(project.day_file("2026-12-23"))
        .unwrap()
        .write_all(torn_line.as_bytes())
        .unwrap();

    let reopened = project.open_journal_at("2026-12-23T12:00:00Z");

    let events = reopened.read_after(0).unwrap();
    assert_eq!(sequence_numbers(&events), [1, 2, 3]);
    assert_eq!(events[2].occurrence.time, time("2026-12-23T12:00:00Z"));
    assert_eq!(
        events[2].occurrence.kind,
        EventKind::JournalRepaired {
            file: "2026-12-23.jsonl".to_owned(),
            dropped_bytes: torn_line.len() as u64,
        }
    );
    let content_after_the_repair = fs::read_to_string(project.day_file("2026-12-23")).unwrap();
    assert!(content_after_the_repair.starts_with(&content_before_the_crash));
    assert!(!content_after_the_repair.contains(torn_line));
}

#[test]
fn journal_with_a_complete_last_line_is_opened_without_a_repair() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(&mut journal, &["2026-12-23T10:00:00Z"]);
    drop(journal);

    let reopened = project.open_journal_at("2026-12-23T12:00:00Z");

    let events = reopened.read_after(0).unwrap();
    assert_eq!(sequence_numbers(&events), [1]);
    assert_eq!(events[0].occurrence.kind, EventKind::AgentMessage);
}

#[test]
fn torn_only_line_of_a_journal_is_repaired_from_the_first_sequence_number() {
    let project = ProjectOnDisk::create();
    fs::create_dir_all(project.directory.journal_directory()).unwrap();
    fs::write(project.day_file("2026-12-23"), r#"{"project":"de"#).unwrap();

    let mut journal = project.open_journal_at("2026-12-24T08:00:00Z");
    let appended = append_agent_messages(&mut journal, &["2026-12-24T09:00:00Z"]);
    drop(journal);
    let reopened = project.open_journal_at("2026-12-24T10:00:00Z");

    let events = reopened.read_after(0).unwrap();
    assert_eq!(appended, [2]);
    assert_eq!(sequence_numbers(&events), [1, 2]);
    assert_eq!(
        events[0].occurrence.kind,
        EventKind::JournalRepaired {
            file: "2026-12-23.jsonl".to_owned(),
            dropped_bytes: 14,
        }
    );
    assert_eq!(
        fs::read_to_string(project.day_file("2026-12-23")).unwrap(),
        ""
    );
}

#[test]
fn files_that_are_not_day_files_are_left_alone() {
    let project = ProjectOnDisk::create();
    fs::create_dir_all(project.directory.journal_directory()).unwrap();
    let foreign_file = project.directory.journal_directory().join(".DS_Store");
    fs::write(&foreign_file, "not a journal").unwrap();

    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    let appended = append_agent_messages(&mut journal, &["2026-12-23T10:00:00Z"]);

    assert_eq!(appended, [1]);
    assert_eq!(sequence_numbers(&journal.read_after(0).unwrap()), [1]);
    assert_eq!(fs::read_to_string(foreign_file).unwrap(), "not a journal");
}

#[test]
fn body_text_is_stored_outside_the_event() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    let message_text = "Готово: журнал пишет события по дням.";

    let event = journal
        .append_with_body(
            agent_message_at("2026-12-23T10:00:00Z"),
            message_text.as_bytes(),
        )
        .unwrap();

    let reference = event.body.clone().unwrap();
    let journal_line = fs::read_to_string(project.day_file("2026-12-23")).unwrap();
    assert!(!journal_line.contains(message_text));
    assert!(journal_line.contains(reference.as_str()));
    assert_eq!(
        fs::read(
            project
                .directory
                .bodies_directory()
                .join(reference.as_str())
        )
        .unwrap(),
        message_text.as_bytes()
    );
    assert_eq!(
        journal.read_body(&reference).unwrap(),
        message_text.as_bytes()
    );
    assert_eq!(journal.read_after(0).unwrap(), [event]);
}

#[test]
fn event_appended_without_a_body_has_no_reference() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");

    let event = journal
        .append(agent_message_at("2026-12-23T10:00:00Z"))
        .unwrap();

    assert_eq!(event.body, None);
}

#[test]
fn body_reference_pointing_outside_the_store_is_rejected() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append_agent_messages(&mut journal, &["2026-12-23T10:00:00Z"]);

    for reference in ["../journal/2026-12-23.jsonl", "/etc/hosts"] {
        let outcome = journal.read_body(&BodyReference::new(reference));

        assert!(matches!(
            outcome,
            Err(JournalError::BodyReferenceOutsideStore { .. })
        ));
    }
}
