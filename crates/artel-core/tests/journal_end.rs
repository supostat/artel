mod project_on_disk;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::Command;

use artel_core::journal::Journal;
use artel_proto::{Event, EventKind, UnverifiedJournalReason};

use project_on_disk::{ProjectOnDisk, agent_message_at, time};

const DAY: &str = "2026-12-23";
const NEXT_DAY: &str = "2026-12-24";
const REOPENED_AT: &str = "2026-12-24T18:00:00Z";
const APPROVAL_NOBODY_GAVE: &str = r#"{"v":1,"seq":5,"time":"2026-12-24T12:00:00Z","project":"demo","task":1,"type":"step_approved"}"#;
const SHA256_OF_NOTHING: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const SHA256_OF_HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
const SHA256_OF_CHANGED: &str = "d67e2e944994496c8d8ec76eed0cf9f09679448d584b532bebf941852a37f5ed";

type Named<Change> = (&'static str, Change);

struct WrittenProject {
    project: ProjectOnDisk,
    events: Vec<Event>,
}

impl WrittenProject {
    fn with_two_events_in_each_of_two_days() -> Self {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
        let events = vec![
            append(&mut journal, "2026-12-23T10:00:00Z"),
            journal
                .append_with_body(agent_message_at("2026-12-23T11:00:00Z"), b"hello")
                .unwrap(),
            append(&mut journal, "2026-12-24T10:00:00Z"),
            append(&mut journal, "2026-12-24T11:00:00Z"),
        ];
        Self { project, events }
    }

    fn reopened(&self) -> Vec<Event> {
        self.project
            .open_journal_at(REOPENED_AT)
            .read_after(0)
            .unwrap()
    }

    fn assert_reopened_with(&self, found: &[EventKind]) {
        self.assert_reopened_with_events(&self.events, found);
    }

    fn assert_reopened_with_events(&self, kept: &[Event], found: &[EventKind]) {
        let events = self.reopened();
        assert_eq!(events[..kept.len()], *kept);
        assert_eq!(kinds(&events[kept.len()..]), found);
        assert_eq!(self.reopened(), events);
    }

    fn change(&self, file: &Path, from: &str, to: &str) {
        let content = fs::read_to_string(file).unwrap();
        assert!(content.contains(from), "{content}");
        fs::write(file, content.replacen(from, to, 1)).unwrap();
    }

    fn drop_the_last_line_of(&self, file: &Path) {
        let content = fs::read_to_string(file).unwrap();
        let lines: Vec<&str> = content.split_inclusive('\n').collect();
        fs::write(file, lines[..lines.len() - 1].concat()).unwrap();
    }
}

fn append(journal: &mut Journal, at: &str) -> Event {
    journal.append(agent_message_at(at)).unwrap()
}

fn add_to(file: &Path, content: &str) {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap()
        .write_all(content.as_bytes())
        .unwrap();
}

fn kinds(events: &[Event]) -> Vec<EventKind> {
    events
        .iter()
        .map(|event| event.occurrence.kind.clone())
        .collect()
}

fn found_in(file: &str, foreign: u64, returned: u64) -> EventKind {
    EventKind::ForeignLinesFound {
        file: file.to_owned(),
        foreign,
        returned,
        lost: Vec::new(),
        unverified: None,
    }
}

fn completed(file: &str) -> EventKind {
    EventKind::JournalRepaired {
        file: file.to_owned(),
        dropped_bytes: 0,
    }
}

fn unverified(reason: UnverifiedJournalReason, lines: u64) -> EventKind {
    EventKind::UnverifiedJournalFound { reason, lines }
}

#[test]
fn journal_without_events_ends_with_the_number_zero() {
    let project = ProjectOnDisk::create();

    assert_eq!(
        fs::read_to_string(project.journal_end()).unwrap(),
        format!("0 {SHA256_OF_NOTHING}\n")
    );
    let reopened = project.open_journal_at(REOPENED_AT);
    assert_eq!(reopened.read_after(0).unwrap(), []);
}

#[test]
fn end_names_the_last_event_and_keeps_its_record_of_the_ledger() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    append(&mut journal, "2026-12-23T10:00:00Z");
    journal
        .append_with_body(agent_message_at("2026-12-23T11:00:00Z"), b"hello")
        .unwrap();

    let end = fs::read_to_string(project.journal_end()).unwrap();
    let ledger = fs::read_to_string(project.ledger(DAY)).unwrap();

    let (first_line, records) = end.split_once('\n').unwrap();
    let (number, chain) = first_line.split_once(' ').unwrap();
    assert_eq!(number, "2");
    assert_eq!(chain.len(), 64);
    assert!(records.starts_with(SHA256_OF_HELLO), "{records}");
    assert!(ledger.ends_with(records));
    assert_eq!(records.lines().count(), 1);
}

#[test]
fn findings_recorded_together_stand_in_the_end_together() {
    let WrittenProject { project, .. } = WrittenProject::with_two_events_in_each_of_two_days();
    add_to(
        &project.ledger(NEXT_DAY),
        &format!("- {APPROVAL_NOBODY_GAVE}\n"),
    );
    add_to(
        &project.day_file(NEXT_DAY),
        &format!("{APPROVAL_NOBODY_GAVE}\n"),
    );

    let events = project.open_journal_at(REOPENED_AT).read_after(4).unwrap();

    let end = fs::read_to_string(project.journal_end()).unwrap();
    assert_eq!(events.len(), 2);
    assert!(end.starts_with("6 "), "{end}");
    assert_eq!(end.lines().count(), 3);
    assert_eq!(
        project.open_journal_at(REOPENED_AT).read_after(4).unwrap(),
        events
    );
}

#[test]
fn event_that_reached_only_the_end_before_a_crash_is_written_into_the_journal() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    written.drop_the_last_line_of(&written.project.ledger(NEXT_DAY));
    written.drop_the_last_line_of(&written.project.day_file(NEXT_DAY));

    written.assert_reopened_with(&[
        completed("2026-12-24.ledger"),
        completed("2026-12-24.jsonl"),
    ]);
}

#[test]
fn first_event_of_a_day_that_reached_only_the_end_is_written_into_the_journal() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    let events = vec![
        append(&mut journal, "2026-12-23T10:00:00Z"),
        append(&mut journal, "2026-12-24T10:00:00Z"),
    ];
    fs::remove_file(project.ledger(NEXT_DAY)).unwrap();
    fs::remove_file(project.day_file(NEXT_DAY)).unwrap();

    let written = WrittenProject { project, events };

    written.assert_reopened_with(&[
        completed("2026-12-24.ledger"),
        completed("2026-12-24.jsonl"),
    ]);
}

#[test]
fn event_that_reached_the_end_and_the_ledger_before_a_crash_is_completed() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    written.drop_the_last_line_of(&written.project.day_file(NEXT_DAY));

    written.assert_reopened_with(&[completed("2026-12-24.jsonl")]);
}

#[test]
fn record_of_the_ledger_torn_by_a_crash_is_completed_from_the_end() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    let ledger = written.project.ledger(NEXT_DAY);
    let content = fs::read(&ledger).unwrap();
    fs::write(&ledger, &content[..content.len() - 9]).unwrap();
    written.drop_the_last_line_of(&written.project.day_file(NEXT_DAY));

    written.assert_reopened_with(&[
        completed("2026-12-24.ledger"),
        completed("2026-12-24.jsonl"),
    ]);
}

#[test]
fn end_is_taken_back_when_the_event_cannot_be_written() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
    let first = append(&mut journal, "2026-12-23T10:00:00Z");
    let end_before = fs::read(project.journal_end()).unwrap();
    let journal_directory = project.directory.journal_directory();
    let moved_away = journal_directory.with_added_extension("away");
    fs::rename(&journal_directory, &moved_away).unwrap();

    let refusal = journal.append(agent_message_at("2026-12-24T10:00:00Z"));

    assert!(refusal.is_err());
    assert_eq!(fs::read(project.journal_end()).unwrap(), end_before);
    fs::rename(&moved_away, &journal_directory).unwrap();
    let second = append(&mut journal, "2026-12-24T11:00:00Z");
    assert_eq!(second.sequence_number, 2);
    let written = WrittenProject {
        project,
        events: vec![first, second],
    };
    written.assert_reopened_with(&[]);
}

#[test]
fn end_spoiled_while_arteld_works_is_replaced_by_the_next_event() {
    let spoil: [Named<fn(&Path)>; 6] = [
        ("removed", |end| fs::remove_file(end).unwrap()),
        ("removed with its directory", |end| {
            fs::remove_dir_all(end.parent().unwrap()).unwrap();
        }),
        ("changed", |end| {
            fs::write(end, format!("0 {SHA256_OF_NOTHING}\n")).unwrap();
        }),
        ("a directory", |end| {
            fs::remove_file(end).unwrap();
            fs::create_dir(end).unwrap();
            fs::write(end.join("inside"), "kept").unwrap();
        }),
        ("a pipe", |end| {
            fs::remove_file(end).unwrap();
            assert!(Command::new("mkfifo").arg(end).status().unwrap().success());
        }),
        ("a link", |end| {
            let target = end.with_added_extension("target");
            fs::rename(end, &target).unwrap();
            symlink(&target, end).unwrap();
        }),
    ];
    for (name, spoil) in spoil {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at("2026-12-23T09:00:00Z");
        let first = append(&mut journal, "2026-12-23T10:00:00Z");
        spoil(&project.journal_end());

        let second = append(&mut journal, "2026-12-23T11:00:00Z");

        assert!(
            journal.take_the_events_about_the_findings().is_empty(),
            "{name}"
        );
        assert!(
            fs::symlink_metadata(project.journal_end())
                .unwrap()
                .is_file(),
            "{name}"
        );
        let put_aside = project.journal_end().with_added_extension("foreign");
        assert_eq!(put_aside.join("inside").exists(), name == "a directory");
        let written = WrittenProject {
            project,
            events: vec![first, second],
        };
        written.assert_reopened_with(&[]);
    }
}

#[test]
fn removed_ledger_of_one_day_is_built_anew_from_the_day_file() {
    for day in [DAY, NEXT_DAY] {
        let written = WrittenProject::with_two_events_in_each_of_two_days();
        let ledger = written.project.ledger(day);
        let records = fs::read_to_string(&ledger).unwrap();
        fs::remove_file(&ledger).unwrap();

        written.assert_reopened_with(&[found_in(&format!("{day}.ledger"), 0, 2)]);

        assert!(fs::read_to_string(&ledger).unwrap().starts_with(&records));
    }
}

#[test]
fn foreign_line_beside_removed_ledgers_is_taken_out() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    written.project.remove_the_ledgers();
    add_to(
        &written.project.day_file(NEXT_DAY),
        &format!("{APPROVAL_NOBODY_GAVE}\nnot an event\n"),
    );

    written.assert_reopened_with(&[
        found_in("2026-12-23.ledger", 0, 2),
        found_in("2026-12-24.ledger", 0, 2),
        found_in("2026-12-24.jsonl", 2, 0),
    ]);
    assert_eq!(
        fs::read_to_string(written.project.day_file(NEXT_DAY).with_extension("foreign")).unwrap(),
        format!("{APPROVAL_NOBODY_GAVE}\nnot an event\n")
    );
}

#[test]
fn planted_day_is_foreign_with_the_ledgers_and_without_them() {
    for ledgers_are_removed in [false, true] {
        let written = WrittenProject::with_two_events_in_each_of_two_days();
        let planted = written.project.day_file("2026-12-25");
        fs::write(&planted, format!("{APPROVAL_NOBODY_GAVE}\n")).unwrap();
        if ledgers_are_removed {
            written.project.remove_the_ledgers();
        }

        let events = written.reopened();

        assert_eq!(events[..4], written.events);
        assert!(kinds(&events[4..]).contains(&found_in("2026-12-25.jsonl", 1, 0)));
        assert!(!kinds(&events).contains(&EventKind::StepApproved));
        assert_eq!(fs::read_to_string(&planted).unwrap(), "");
    }
}

#[test]
fn day_planted_before_the_ledgers_that_stand_does_not_hide_the_journal() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    fs::write(
        written.project.day_file("2026-12-22"),
        format!("{APPROVAL_NOBODY_GAVE}\n"),
    )
    .unwrap();

    written.assert_reopened_with(&[found_in("2026-12-22.jsonl", 1, 0)]);
}

#[test]
fn line_written_into_both_files_while_arteld_is_off_is_foreign() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    add_to(
        &written.project.ledger(NEXT_DAY),
        &format!("- {APPROVAL_NOBODY_GAVE}\n"),
    );
    add_to(
        &written.project.day_file(NEXT_DAY),
        &format!("{APPROVAL_NOBODY_GAVE}\n"),
    );

    written.assert_reopened_with(&[
        found_in("2026-12-24.ledger", 1, 0),
        found_in("2026-12-24.jsonl", 1, 0),
    ]);
}

#[test]
fn last_event_replaced_by_a_foreign_line_in_both_files_comes_back_from_the_end() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    for (file, foreign_line) in [
        (
            written.project.ledger(NEXT_DAY),
            format!("- {APPROVAL_NOBODY_GAVE}\n"),
        ),
        (
            written.project.day_file(NEXT_DAY),
            format!("{APPROVAL_NOBODY_GAVE}\n"),
        ),
    ] {
        written.drop_the_last_line_of(&file);
        add_to(&file, &foreign_line);
    }

    written.assert_reopened_with(&[
        found_in("2026-12-24.ledger", 1, 1),
        found_in("2026-12-24.jsonl", 1, 1),
    ]);
}

#[test]
fn end_put_back_after_it_was_copied_rolls_the_journal_back_with_a_finding() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    let copied = fs::read(written.project.journal_end()).unwrap();
    let mut journal = written.project.open_journal_at("2026-12-24T12:00:00Z");
    append(&mut journal, "2026-12-24T13:00:00Z");
    let last = append(&mut journal, "2026-12-24T14:00:00Z");
    drop(journal);
    fs::write(written.project.journal_end(), copied).unwrap();

    written.assert_reopened_with(&[
        found_in("2026-12-24.ledger", 2, 0),
        found_in("2026-12-24.jsonl", 2, 0),
    ]);

    let foreign =
        fs::read_to_string(written.project.day_file(NEXT_DAY).with_extension("foreign")).unwrap();
    assert!(foreign.contains(&serde_json::to_string(&last).unwrap()));
}

#[test]
fn journal_without_its_end_is_accepted_as_unverified_and_said_once() {
    let lose: [Named<fn(&ProjectOnDisk)>; 7] = [
        ("removed", |project| {
            fs::remove_file(project.journal_end()).unwrap();
        }),
        ("empty", |project| {
            fs::write(project.journal_end(), "").unwrap()
        }),
        ("without the last newline", |project| {
            let end = fs::read(project.journal_end()).unwrap();
            fs::write(project.journal_end(), &end[..end.len() - 1]).unwrap();
        }),
        ("with a changed number", |project| {
            let end = fs::read_to_string(project.journal_end()).unwrap();
            fs::write(project.journal_end(), end.replacen('4', "9", 1)).unwrap();
        }),
        ("without the lines of the last write", |project| {
            let end = fs::read_to_string(project.journal_end()).unwrap();
            let (first_line, _) = end.split_once('\n').unwrap();
            fs::write(project.journal_end(), format!("{first_line}\n")).unwrap();
        }),
        ("a link to the end", |project| {
            let target = project.journal_end().with_added_extension("target");
            fs::rename(project.journal_end(), &target).unwrap();
            symlink(&target, project.journal_end()).unwrap();
        }),
        ("without the accepted data directory", |project| {
            fs::remove_file(project.daemon_record().directory().join("data-directory")).unwrap();
        }),
    ];
    for (name, lose) in lose {
        let written = WrittenProject::with_two_events_in_each_of_two_days();
        lose(&written.project);

        let events = written.reopened();

        assert_eq!(events[..4], written.events, "{name}");
        assert_eq!(
            kinds(&events[4..]),
            [unverified(UnverifiedJournalReason::RecordMissing, 4)],
            "{name}"
        );
        assert_eq!(events[4].sequence_number, 5, "{name}");
        assert_eq!(events[4].occurrence.time, time(REOPENED_AT), "{name}");
        assert_eq!(written.reopened(), events, "{name}");
    }
}

#[test]
fn numbers_of_an_unverified_journal_never_start_over() {
    let journal_with_a_line_numbered = |number: u64| {
        let written = WrittenProject::with_two_events_in_each_of_two_days();
        written.project.remove_the_ledgers();
        fs::remove_file(written.project.journal_end()).unwrap();
        let line = APPROVAL_NOBODY_GAVE.replace("\"seq\":5", &format!("\"seq\":{number}"));
        add_to(&written.project.day_file(NEXT_DAY), &format!("{line}\n"));
        written.project
    };

    let without_a_number_for_the_finding = journal_with_a_line_numbered(u64::MAX);
    let refusal = without_a_number_for_the_finding
        .try_to_open_journal_at(REOPENED_AT)
        .err()
        .unwrap()
        .to_string();
    let with_the_last_number_left = journal_with_a_line_numbered(u64::MAX - 1);
    let mut journal = with_the_last_number_left.open_journal_at(REOPENED_AT);
    let found = journal.read_after(u64::MAX - 1).unwrap();
    let refusal_of_the_next_event = journal
        .append(agent_message_at(REOPENED_AT))
        .unwrap_err()
        .to_string();

    let no_number_is_left = format!(
        "event {} of project `demo` leaves no number for the next event",
        u64::MAX
    );
    assert_eq!(refusal, no_number_is_left);
    assert_eq!(
        kinds(&found),
        [unverified(UnverifiedJournalReason::RecordMissing, 5)]
    );
    assert_eq!(found[0].sequence_number, u64::MAX);
    assert_eq!(refusal_of_the_next_event, no_number_is_left);
}

#[test]
fn line_changed_in_the_middle_of_both_files_makes_the_journal_unverified() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    for file in [written.project.ledger(DAY), written.project.day_file(DAY)] {
        written.change(&file, "agent_message", "step_approved");
    }

    let events = written.reopened();

    assert_eq!(events[0].occurrence.kind, EventKind::StepApproved);
    assert_eq!(events[1..4], written.events[1..]);
    assert_eq!(
        kinds(&events[4..]),
        [unverified(UnverifiedJournalReason::RecordDiffers, 4)]
    );
    assert_eq!(written.reopened(), events);
}

#[test]
fn text_changed_together_with_its_record_makes_the_journal_unverified() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    written.change(
        &written.project.ledger(DAY),
        SHA256_OF_HELLO,
        SHA256_OF_CHANGED,
    );

    written.assert_reopened_with(&[unverified(UnverifiedJournalReason::RecordDiffers, 4)]);
}

#[test]
fn text_changed_beside_a_removed_ledger_makes_the_journal_unverified() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    let reference = written.events[1].body.as_ref().unwrap();
    let text = written
        .project
        .directory
        .bodies_directory()
        .join(reference.as_str());
    fs::write(text, "changed").unwrap();
    fs::remove_file(written.project.ledger(DAY)).unwrap();

    written.assert_reopened_with(&[unverified(UnverifiedJournalReason::RecordDiffers, 4)]);
}

#[test]
fn journal_shorter_than_its_end_goes_on_with_the_numbers_of_the_end() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    fs::remove_file(written.project.ledger(NEXT_DAY)).unwrap();
    fs::remove_file(written.project.day_file(NEXT_DAY)).unwrap();

    written.assert_reopened_with_events(
        &written.events[..2],
        &[unverified(UnverifiedJournalReason::RecordDiffers, 2)],
    );
    assert_eq!(written.reopened()[2].sequence_number, 5);
}

#[test]
fn removed_journal_directory_is_noticed_by_the_end() {
    let written = WrittenProject::with_two_events_in_each_of_two_days();
    fs::remove_dir_all(written.project.directory.journal_directory()).unwrap();

    written.assert_reopened_with_events(
        &[],
        &[unverified(UnverifiedJournalReason::RecordDiffers, 0)],
    );
    assert_eq!(written.reopened()[0].sequence_number, 5);
}

#[test]
fn project_added_while_arteld_works_has_its_end_at_once() {
    let project = ProjectOnDisk::create();
    fs::remove_file(project.journal_end()).unwrap();
    add_to(
        &project.day_file(NEXT_DAY),
        &format!("{APPROVAL_NOBODY_GAVE}\n"),
    );

    let begun = project.begin_journal_at("2026-12-24T09:00:00Z");

    let events = begun.read_after(0).unwrap();
    assert_eq!(kinds(&events), [found_in("2026-12-24.jsonl", 1, 0)]);
    drop(begun);
    let written = WrittenProject { project, events };
    written.assert_reopened_with(&[]);
}
