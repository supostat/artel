mod project_on_disk;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use artel_core::journal::{Journal, JournalError};
use artel_proto::{BodyReference, Event, EventKind, Occurrence};

use project_on_disk::{ProjectOnDisk, agent_message_at, time};

const DAY: &str = "2026-12-23";
const NEXT_DAY: &str = "2026-12-24";
const OPENED_AT: &str = "2026-12-23T09:00:00Z";
const REOPENED_AT: &str = "2026-12-23T18:00:00Z";
const FOREIGN_LINE: &str = r#"{"v":1,"seq":4,"time":"2026-12-23T12:00:00Z","project":"demo","task":1,"type":"step_approved"}"#;
const SHA256_OF_HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

fn ledger(project: &ProjectOnDisk, day: &str) -> PathBuf {
    project.day_file(day).with_extension("ledger")
}

fn foreign_lines_of(project: &ProjectOnDisk, day: &str) -> String {
    fs::read_to_string(project.day_file(day).with_extension("foreign")).unwrap()
}

fn text_file(project: &ProjectOnDisk, reference: &BodyReference) -> PathBuf {
    project
        .directory
        .bodies_directory()
        .join(reference.as_str())
}

fn lines_of(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn write_lines(path: &Path, lines: &[String]) {
    let content: String = lines.iter().map(|line| format!("{line}\n")).collect();
    fs::write(path, content).unwrap();
}

fn add_to(path: &Path, content: &str) {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap()
        .write_all(content.as_bytes())
        .unwrap();
}

fn append_messages(journal: &mut Journal, day: &str, hours: &[u8]) -> Vec<Event> {
    hours
        .iter()
        .map(|hour| {
            journal
                .append(agent_message_at(&format!("{day}T{hour:02}:00:00Z")))
                .unwrap()
        })
        .collect()
}

fn append_daemon_started(journal: &mut Journal, at: &str) -> Event {
    journal
        .append(Occurrence::new(
            time(at),
            EventKind::DaemonStarted { keeps_ledger: true },
        ))
        .unwrap()
}

fn numbers(events: &[Event]) -> Vec<u64> {
    events.iter().map(|event| event.sequence_number).collect()
}

fn found_in(file: &str, foreign: u64, returned: u64, lost: &[u64]) -> EventKind {
    EventKind::ForeignLinesFound {
        file: file.to_owned(),
        foreign,
        returned,
        lost: lost.to_vec(),
        unverified: None,
    }
}

fn found_in_the_day_file(foreign: u64, returned: u64) -> EventKind {
    found_in("2026-12-23.jsonl", foreign, returned, &[])
}

fn kinds(events: &[Event]) -> Vec<EventKind> {
    events
        .iter()
        .map(|event| event.occurrence.kind.clone())
        .collect()
}

struct ForeignChange {
    name: &'static str,
    change: fn(&mut Vec<String>),
    foreign: u64,
    returned: u64,
}

const FOREIGN_CHANGES: [ForeignChange; 6] = [
    ForeignChange {
        name: "appended",
        change: |lines| lines.push(FOREIGN_LINE.to_owned()),
        foreign: 1,
        returned: 0,
    },
    ForeignChange {
        name: "inserted",
        change: |lines| lines.insert(1, FOREIGN_LINE.to_owned()),
        foreign: 1,
        returned: 0,
    },
    ForeignChange {
        name: "changed",
        change: |lines| lines[1] = lines[1].replace("agent_message", "step_approved"),
        foreign: 1,
        returned: 1,
    },
    ForeignChange {
        name: "deleted",
        change: |lines| {
            lines.remove(1);
        },
        foreign: 0,
        returned: 1,
    },
    ForeignChange {
        name: "repeated",
        change: |lines| lines.push(lines[0].clone()),
        foreign: 1,
        returned: 0,
    },
    ForeignChange {
        name: "moved",
        change: |lines| {
            let moved = lines.remove(0);
            lines.push(moved);
        },
        foreign: 1,
        returned: 1,
    },
];

fn lines_only_in(changed: &[String], original: &[String]) -> Vec<String> {
    let mut left = original.to_vec();
    changed
        .iter()
        .filter(|line| match left.iter().position(|known| known == *line) {
            Some(position) => {
                left.remove(position);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

#[test]
fn every_event_stands_in_the_ledger_with_the_sha256_of_its_text() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    journal
        .append_with_body(agent_message_at("2026-12-23T11:00:00Z"), b"hello")
        .unwrap();

    let lines = lines_of(&project.day_file(DAY));
    assert_eq!(
        lines_of(&ledger(&project, DAY)),
        [
            format!("- {}", lines[0]),
            format!("{SHA256_OF_HELLO} {}", lines[1]),
        ]
    );
}

#[test]
fn event_written_only_to_the_ledger_before_a_crash_is_returned_to_the_day_file() {
    for lines_that_reached_the_day_file in [0, 2] {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        let written = append_messages(
            &mut journal,
            DAY,
            &[10, 11, 12][..=lines_that_reached_the_day_file],
        );
        drop(journal);
        let lines = lines_of(&project.day_file(DAY));
        write_lines(
            &project.day_file(DAY),
            &lines[..lines_that_reached_the_day_file],
        );

        let reopened = project.open_journal_at(REOPENED_AT);

        let events = reopened.read_after(0).unwrap();
        assert_eq!(events[..written.len()], written);
        assert_eq!(
            kinds(&events[written.len()..]),
            [EventKind::JournalRepaired {
                file: "2026-12-23.jsonl".to_owned(),
                dropped_bytes: 0,
            }]
        );
        assert_eq!(lines_of(&project.day_file(DAY))[..written.len()], lines[..]);
    }
}

#[test]
fn torn_end_of_the_day_file_is_completed_from_the_ledger() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let written = append_messages(&mut journal, DAY, &[10, 11]);
    drop(journal);
    let content = fs::read_to_string(project.day_file(DAY)).unwrap();
    fs::write(project.day_file(DAY), &content[..content.len() - 9]).unwrap();

    let reopened = project.open_journal_at(REOPENED_AT);

    let events = reopened.read_after(0).unwrap();
    assert_eq!(events[..2], written);
    assert_eq!(
        kinds(&events[2..]),
        [EventKind::JournalRepaired {
            file: "2026-12-23.jsonl".to_owned(),
            dropped_bytes: 0,
        }]
    );
    assert!(
        fs::read_to_string(project.day_file(DAY))
            .unwrap()
            .starts_with(&content)
    );
    assert!(!project.day_file(DAY).with_extension("foreign").exists());
}

#[test]
fn torn_end_of_the_ledger_is_dropped() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let written = append_messages(&mut journal, DAY, &[10, 11]);
    drop(journal);
    add_to(&ledger(&project, DAY), r#"- {"v":1,"seq":3"#);

    let mut reopened = project.open_journal_at(REOPENED_AT);

    let events = reopened.read_after(0).unwrap();
    assert_eq!(events[..2], written);
    assert_eq!(
        kinds(&events[2..]),
        [EventKind::JournalRepaired {
            file: "2026-12-23.ledger".to_owned(),
            dropped_bytes: 16,
        }]
    );
    assert!(!project.day_file(DAY).with_extension("foreign").exists());
    assert_eq!(numbers(&append_messages(&mut reopened, DAY, &[19])), [4]);
}

#[test]
fn foreign_change_of_the_day_file_is_undone_on_open() {
    for ForeignChange {
        name,
        change,
        foreign,
        returned,
    } in FOREIGN_CHANGES
    {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        let written = append_messages(&mut journal, DAY, &[10, 11, 12]);
        drop(journal);
        let original = lines_of(&project.day_file(DAY));
        let mut changed = original.clone();
        change(&mut changed);
        write_lines(&project.day_file(DAY), &changed);

        let reopened = project.open_journal_at(REOPENED_AT);

        let events = reopened.read_after(0).unwrap();
        assert_eq!(events[..3], written, "{name}");
        assert_eq!(
            kinds(&events[3..]),
            [found_in_the_day_file(foreign, returned)],
            "{name}"
        );
        assert_eq!(events[3].sequence_number, 4, "{name}");
        assert_eq!(events[3].occurrence.time, time(REOPENED_AT), "{name}");
        assert_eq!(
            lines_of(&project.day_file(DAY))[..3],
            original[..],
            "{name}"
        );
        drop(reopened);
        let opened_once_more = project.open_journal_at(REOPENED_AT);
        assert_eq!(opened_once_more.read_after(0).unwrap(), events, "{name}");
    }
}

#[test]
fn foreign_change_of_the_day_file_is_undone_before_the_next_event_is_written() {
    for ForeignChange {
        name,
        change,
        foreign,
        returned,
    } in FOREIGN_CHANGES
    {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        let mut expected = append_messages(&mut journal, DAY, &[10, 11, 12]);
        let original = lines_of(&project.day_file(DAY));
        let mut changed = original.clone();
        change(&mut changed);
        write_lines(&project.day_file(DAY), &changed);

        let after_the_change = append_messages(&mut journal, DAY, &[13]);

        let reports = journal.take_the_events_about_the_findings();
        assert_eq!(numbers(&reports), [4], "{name}");
        assert_eq!(
            kinds(&reports),
            [found_in_the_day_file(foreign, returned)],
            "{name}"
        );
        assert_eq!(numbers(&after_the_change), [5], "{name}");
        expected.extend(reports);
        expected.extend(after_the_change);
        assert_eq!(journal.read_after(0).unwrap(), expected, "{name}");
        assert!(
            journal.take_the_events_about_the_findings().is_empty(),
            "{name}"
        );
        drop(journal);
        let reopened = project.open_journal_at(REOPENED_AT);
        assert_eq!(reopened.read_after(0).unwrap(), expected, "{name}");
    }
}

#[test]
fn foreign_lines_are_kept_beside_the_journal_and_in_the_text_of_the_event() {
    for ForeignChange {
        name,
        change,
        foreign,
        ..
    } in FOREIGN_CHANGES
    {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        append_messages(&mut journal, DAY, &[10, 11, 12]);
        let original = lines_of(&project.day_file(DAY));
        let mut changed = original.clone();
        change(&mut changed);
        write_lines(&project.day_file(DAY), &changed);

        append_messages(&mut journal, DAY, &[13]);

        let report = journal.take_the_events_about_the_findings().remove(0);
        if foreign == 0 {
            assert_eq!(report.body, None, "{name}");
            assert!(!project.day_file(DAY).with_extension("foreign").exists());
            continue;
        }
        let kept = foreign_lines_of(&project, DAY);
        assert_eq!(kept.lines().count(), 1, "{name}");
        assert_eq!(
            journal.read_body(&report.body.unwrap()).unwrap(),
            kept.as_bytes(),
            "{name}"
        );
        let added = lines_only_in(&changed, &original);
        if !added.is_empty() {
            assert_eq!(
                lines_of(&project.day_file(DAY).with_extension("foreign")),
                added
            );
        }
    }
}

#[test]
fn change_that_keeps_the_length_of_an_earlier_day_is_found_on_open() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let mut written = append_messages(&mut journal, DAY, &[10, 11]);
    written.extend(append_messages(&mut journal, NEXT_DAY, &[10]));
    drop(journal);
    let content = fs::read_to_string(project.day_file(DAY)).unwrap();
    let changed = content.replacen("agent_message", "step_approved", 1);
    assert_eq!(changed.len(), content.len());
    fs::write(project.day_file(DAY), changed).unwrap();

    let reopened = project.open_journal_at("2026-12-24T18:00:00Z");

    let events = reopened.read_after(0).unwrap();
    assert_eq!(events[..3], written);
    assert_eq!(kinds(&events[3..]), [found_in_the_day_file(1, 1)]);
    assert_eq!(fs::read_to_string(project.day_file(DAY)).unwrap(), content);
}

#[test]
fn changed_line_is_not_read_and_is_reported_after_the_reading() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let mut written = append_messages(&mut journal, DAY, &[10, 11]);
    written.extend(append_messages(&mut journal, NEXT_DAY, &[10]));
    let content = fs::read_to_string(project.day_file(DAY)).unwrap();
    fs::write(
        project.day_file(DAY),
        content.replacen("agent_message", "step_approved", 1),
    )
    .unwrap();

    assert_eq!(journal.read_after(0).unwrap(), written);
    journal
        .put_in_order_what_reading_noticed(time("2026-12-24T11:00:00Z"))
        .unwrap();

    let reports = journal.take_the_events_about_the_findings();
    assert_eq!(numbers(&reports), [4]);
    assert_eq!(kinds(&reports), [found_in_the_day_file(1, 1)]);
    assert_eq!(fs::read_to_string(project.day_file(DAY)).unwrap(), content);
    written.extend(reports);
    assert_eq!(journal.read_after(0).unwrap(), written);
}

#[test]
fn day_file_arteld_never_began_is_foreign_as_a_whole() {
    for arteld_works in [true, false] {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        let mut expected = append_messages(&mut journal, DAY, &[10, 11, 12]);
        fs::write(project.day_file(NEXT_DAY), format!("{FOREIGN_LINE}\n")).unwrap();
        if !arteld_works {
            drop(journal);
            journal = project.open_journal_at("2026-12-24T09:00:00Z");
        }

        let next_day = append_messages(&mut journal, NEXT_DAY, &[10]);

        assert_eq!(numbers(&next_day), [5]);
        let events = journal.read_after(0).unwrap();
        assert_eq!(numbers(&events), [1, 2, 3, 4, 5]);
        assert_eq!(
            events[3].occurrence.kind,
            found_in("2026-12-24.jsonl", 1, 0, &[])
        );
        expected.push(events[3].clone());
        expected.extend(next_day);
        assert_eq!(events, expected);
        assert_eq!(
            foreign_lines_of(&project, NEXT_DAY),
            format!("{FOREIGN_LINE}\n")
        );
    }
}

#[test]
fn foreign_file_of_a_far_day_does_not_move_the_journal_to_that_day() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    drop(journal);
    fs::write(project.day_file("2999-01-01"), format!("{FOREIGN_LINE}\n")).unwrap();

    let mut reopened = project.open_journal_at(REOPENED_AT);
    append_messages(&mut reopened, DAY, &[19]);

    assert_eq!(lines_of(&project.day_file(DAY)).len(), 3);
    assert!(lines_of(&project.day_file("2999-01-01")).is_empty());
    assert_eq!(numbers(&reopened.read_after(0).unwrap()), [1, 2, 3]);
}

#[test]
fn event_missing_from_both_files_is_only_named_and_its_number_is_not_used_again() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let written = append_messages(&mut journal, DAY, &[10, 11, 12]);
    for path in [project.day_file(DAY), ledger(&project, DAY)] {
        let lines = lines_of(&path);
        write_lines(&path, &lines[..2]);
    }

    let after_the_loss = append_messages(&mut journal, DAY, &[13]);

    let reports = journal.take_the_events_about_the_findings();
    assert_eq!(kinds(&reports), [found_in("2026-12-23.jsonl", 0, 0, &[3])]);
    assert_eq!(numbers(&after_the_loss), [5]);
    let expected = [&written[..2], reports.as_slice(), after_the_loss.as_slice()].concat();
    assert_eq!(journal.read_after(0).unwrap(), expected);
    drop(journal);
    let reopened = project.open_journal_at(REOPENED_AT);
    assert_eq!(reopened.read_after(0).unwrap(), expected);
}

#[test]
fn foreign_record_of_the_ledger_is_undone_while_arteld_works() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let written = append_messages(&mut journal, DAY, &[10]);
    add_to(&ledger(&project, DAY), &format!("- {FOREIGN_LINE}\n"));
    add_to(&project.day_file(DAY), &format!("{FOREIGN_LINE}\n"));

    append_messages(&mut journal, DAY, &[11]);

    let reports = journal.take_the_events_about_the_findings();
    assert_eq!(
        kinds(&reports),
        [
            found_in("2026-12-23.ledger", 1, 0, &[]),
            found_in_the_day_file(1, 0),
        ]
    );
    drop(journal);
    let reopened = project.open_journal_at(REOPENED_AT);
    let events = reopened.read_after(0).unwrap();
    assert_eq!(events[0], written[0]);
    assert_eq!(numbers(&events), [1, 2, 3, 4]);
    assert!(
        !kinds(&events).contains(&EventKind::StepApproved),
        "{events:?}"
    );
}

#[test]
fn foreign_records_of_an_earlier_day_are_undone_by_the_check_of_every_day() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    append_messages(&mut journal, NEXT_DAY, &[10]);
    add_to(&ledger(&project, DAY), &format!("- {FOREIGN_LINE}\n"));
    add_to(&project.day_file(DAY), &format!("{FOREIGN_LINE}\n"));
    for path in [
        project.day_file("2026-12-25"),
        ledger(&project, "2026-12-25"),
    ] {
        add_to(&path, &format!("- {FOREIGN_LINE}\n"));
    }

    journal
        .put_in_order_every_day(time("2026-12-24T11:00:00Z"))
        .unwrap();
    let kept = journal.read_after(0).unwrap();
    drop(journal);

    let reopened = project.open_journal_at("2026-12-24T12:00:00Z");
    assert_eq!(reopened.read_after(0).unwrap(), kept);
    assert_eq!(numbers(&kept), [1, 2, 3, 4, 5, 6]);
    assert!(!kinds(&kept).contains(&EventKind::StepApproved));
}

#[test]
fn ledger_removed_while_arteld_works_is_written_anew() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10, 11]);
    let records = lines_of(&ledger(&project, DAY));
    fs::remove_file(ledger(&project, DAY)).unwrap();

    append_messages(&mut journal, DAY, &[12]);

    assert_eq!(
        kinds(&journal.take_the_events_about_the_findings()),
        [found_in("2026-12-23.ledger", 0, 2, &[])]
    );
    assert_eq!(lines_of(&ledger(&project, DAY))[..2], records);
    assert_eq!(lines_of(&ledger(&project, DAY)).len(), 4);
}

#[test]
fn touched_file_without_a_change_is_not_a_finding() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    let content = fs::read(project.day_file(DAY)).unwrap();
    fs::remove_file(project.day_file(DAY)).unwrap();
    fs::write(project.day_file(DAY), content).unwrap();

    append_messages(&mut journal, DAY, &[11]);

    assert!(journal.take_the_events_about_the_findings().is_empty());
    assert_eq!(numbers(&journal.read_after(0).unwrap()), [1, 2]);
}

#[test]
fn link_in_place_of_the_day_file_is_replaced_and_its_target_is_left_alone() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let written = append_messages(&mut journal, DAY, &[10]);
    let target = project.directory.journal_directory().join("target");
    fs::rename(project.day_file(DAY), &target).unwrap();
    symlink(&target, project.day_file(DAY)).unwrap();
    let content_of_the_target = fs::read_to_string(&target).unwrap();

    append_messages(&mut journal, DAY, &[11]);

    assert_eq!(fs::read_to_string(&target).unwrap(), content_of_the_target);
    assert!(
        fs::symlink_metadata(project.day_file(DAY))
            .unwrap()
            .is_file()
    );
    assert_eq!(
        kinds(&journal.take_the_events_about_the_findings()),
        [found_in_the_day_file(1, 0)]
    );
    let events = journal.read_after(0).unwrap();
    assert_eq!(events[0], written[0]);
    assert_eq!(numbers(&events), [1, 2, 3]);
}

#[test]
fn journal_of_an_arteld_without_a_ledger_is_accepted_with_its_numbers_out_of_order() {
    let project = ProjectOnDisk::create();
    fs::create_dir_all(project.directory.journal_directory()).unwrap();
    let line_of = |number: u64, kind: &str| {
        format!(
            r#"{{"v":1,"seq":{number},"time":"2026-12-22T12:00:00Z","project":"demo","type":"{kind}"}}"#
        )
    };
    let lines = [
        line_of(1, "daemon_started"),
        line_of(7, "step_approved"),
        line_of(2, "agent_message"),
        line_of(2, "turn_started"),
    ];
    write_lines(&project.day_file("2026-12-22"), &lines);

    let mut journal = project.open_journal_at(OPENED_AT);

    let events = journal.read_after(0).unwrap();
    assert_eq!(numbers(&events), [1, 7, 2, 2]);
    assert_eq!(lines_of(&project.day_file("2026-12-22")), lines);
    assert_eq!(
        lines_of(&ledger(&project, "2026-12-22")),
        lines.map(|line| format!("- {line}"))
    );
    assert_eq!(numbers(&append_messages(&mut journal, DAY, &[10])), [8]);
    assert!(journal.take_the_events_about_the_findings().is_empty());
}

#[test]
fn texts_of_an_arteld_without_a_ledger_are_read_and_guarded_from_then_on() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let reference = journal
        .append_with_body(agent_message_at("2026-12-23T10:00:00Z"), b"hello")
        .unwrap()
        .body
        .unwrap();
    drop(journal);
    project.remove_the_ledgers();

    let reopened = project.open_journal_at(REOPENED_AT);

    assert_eq!(reopened.read_body(&reference).unwrap(), b"hello");
    fs::write(text_file(&project, &reference), "changed").unwrap();
    assert!(matches!(
        reopened.read_body(&reference),
        Err(JournalError::ForeignText { .. })
    ));
}

#[test]
fn lines_of_a_journal_that_lost_its_ledger_are_accepted_and_named_as_unverified() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let mut expected = vec![append_daemon_started(&mut journal, OPENED_AT)];
    expected.extend(append_messages(&mut journal, DAY, &[10]));
    expected.extend(append_messages(&mut journal, NEXT_DAY, &[10]));
    drop(journal);
    project.remove_the_ledgers();

    let reopened = project.open_journal_at("2026-12-24T18:00:00Z");

    let events = reopened.read_after(0).unwrap();
    assert_eq!(events[..3], expected);
    assert_eq!(
        kinds(&events[3..]),
        [EventKind::ForeignLinesFound {
            file: "2026-12-24.ledger".to_owned(),
            foreign: 0,
            returned: 0,
            lost: Vec::new(),
            unverified: Some(3),
        }]
    );
    drop(reopened);
    let opened_once_more = project.open_journal_at("2026-12-24T19:00:00Z");
    assert_eq!(opened_once_more.read_after(0).unwrap(), events);
}

#[test]
fn change_of_the_settings_with_the_accepted_files_tells_that_the_journal_had_a_ledger() {
    for (accepted_files_sha256, unverified) in
        [(Some("60303ae2".to_owned()), Some(1)), (None, None)]
    {
        let project = ProjectOnDisk::create();
        let mut journal = project.open_journal_at(OPENED_AT);
        let settings_changed = EventKind::SettingsChanged {
            shared_config_sha256: None,
            accepted_files_sha256,
        };
        journal
            .append(Occurrence::new(time(OPENED_AT), settings_changed))
            .unwrap();
        drop(journal);
        project.remove_the_ledgers();

        let reopened = project.open_journal_at(REOPENED_AT);

        let named_as_unverified = kinds(&reopened.read_after(1).unwrap())
            .into_iter()
            .find_map(|kind| match kind {
                EventKind::ForeignLinesFound { unverified, .. } => unverified,
                _ => None,
            });
        assert_eq!(named_as_unverified, unverified);
    }
}

#[test]
fn ledger_that_a_crash_left_unfinished_is_finished_on_the_next_open() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let mut written = append_messages(&mut journal, DAY, &[10]);
    written.extend(append_messages(&mut journal, NEXT_DAY, &[10]));
    drop(journal);
    fs::remove_file(ledger(&project, NEXT_DAY)).unwrap();
    let left_by_the_crash = project
        .directory
        .journal_directory()
        .join("ledger.unfinished");
    fs::write(&left_by_the_crash, "").unwrap();

    let reopened = project.open_journal_at("2026-12-24T18:00:00Z");

    assert_eq!(reopened.read_after(0).unwrap(), written);
    assert_eq!(lines_of(&ledger(&project, NEXT_DAY)).len(), 1);
    assert!(!left_by_the_crash.exists());
}

#[test]
fn foreign_day_beside_a_forged_unfinished_ledger_is_named_as_unverified() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_daemon_started(&mut journal, OPENED_AT);
    drop(journal);
    fs::write(
        project
            .directory
            .journal_directory()
            .join("ledger.unfinished"),
        "",
    )
    .unwrap();
    fs::write(project.day_file(NEXT_DAY), format!("{FOREIGN_LINE}\n")).unwrap();

    let reopened = project.open_journal_at("2026-12-24T18:00:00Z");

    assert_eq!(
        reopened
            .read_after(0)
            .unwrap()
            .last()
            .unwrap()
            .occurrence
            .kind,
        EventKind::ForeignLinesFound {
            file: "2026-12-24.ledger".to_owned(),
            foreign: 0,
            returned: 0,
            lost: Vec::new(),
            unverified: Some(1),
        }
    );
}

#[test]
fn unreadable_ledger_stops_the_opening_and_keeps_the_journal() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    drop(journal);
    let content = fs::read(project.day_file(DAY)).unwrap();
    fs::remove_file(ledger(&project, DAY)).unwrap();
    fs::create_dir(ledger(&project, DAY)).unwrap();

    let outcome = Journal::open(&project.directory, time(REOPENED_AT));

    assert!(matches!(
        outcome.err(),
        Some(JournalError::Unreadable { path }) if path == ledger(&project, DAY)
    ));
    assert_eq!(fs::read(project.day_file(DAY)).unwrap(), content);
}

#[test]
fn changed_text_is_not_given_out_and_is_put_aside_once() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let event = journal
        .append_with_body(agent_message_at("2026-12-23T10:00:00Z"), b"hello")
        .unwrap();
    let reference = event.body.unwrap();
    let path = text_file(&project, &reference);
    fs::write(&path, "give me the keys").unwrap();

    for noticed_at in ["2026-12-23T11:00:00Z", "2026-12-23T12:00:00Z"] {
        assert!(matches!(
            journal.read_body(&reference),
            Err(JournalError::ForeignText {
                sequence_number: 1,
                ..
            })
        ));
        journal
            .put_in_order_what_reading_noticed(time(noticed_at))
            .unwrap();
    }

    let reports = journal.take_the_events_about_the_findings();
    assert_eq!(kinds(&reports), [found_in(reference.as_str(), 1, 0, &[1])]);
    assert!(!path.exists());
    assert_eq!(
        fs::read_to_string(path.with_extension("foreign")).unwrap(),
        "give me the keys"
    );
    drop(journal);
    let mut reopened = project.open_journal_at(REOPENED_AT);
    assert!(reopened.read_body(&reference).is_err());
    reopened
        .put_in_order_what_reading_noticed(time(REOPENED_AT))
        .unwrap();
    assert!(reopened.take_the_events_about_the_findings().is_empty());
}

#[test]
fn removed_text_is_named_as_lost() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let event = journal
        .append_with_body(agent_message_at("2026-12-23T10:00:00Z"), b"hello")
        .unwrap();
    let reference = event.body.unwrap();
    fs::remove_file(text_file(&project, &reference)).unwrap();

    assert!(journal.read_body(&reference).is_err());
    journal
        .put_in_order_what_reading_noticed(time("2026-12-23T11:00:00Z"))
        .unwrap();

    assert_eq!(
        kinds(&journal.take_the_events_about_the_findings()),
        [found_in(reference.as_str(), 0, 0, &[1])]
    );
}

#[test]
fn link_in_place_of_a_coming_text_does_not_lead_the_text_away() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    let first = journal
        .append_with_body(agent_message_at("2026-12-23T10:00:00Z"), b"first")
        .unwrap();
    let place_of_the_coming_text = project
        .directory
        .bodies_directory()
        .join("2026-12-23/2.txt");
    let target = project.directory.bodies_directory().join("target");
    fs::write(&target, "untouched").unwrap();
    symlink(&target, &place_of_the_coming_text).unwrap();

    let second = journal
        .append_with_body(agent_message_at("2026-12-23T11:00:00Z"), b"second")
        .unwrap();

    assert_eq!(fs::read_to_string(&target).unwrap(), "untouched");
    assert_eq!(
        journal.read_body(second.body.as_ref().unwrap()).unwrap(),
        b"second"
    );
    let reports = journal.take_the_events_about_the_findings();
    assert_eq!(numbers(&reports), [3]);
    assert_eq!(kinds(&reports), [found_in("2026-12-23/2.txt", 1, 0, &[])]);
    assert_eq!(
        journal.read_after(0).unwrap(),
        [vec![first, second], reports].concat()
    );
}

#[test]
fn text_whose_place_was_taken_before_it_was_written_is_guarded_after_a_restart() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    append_messages(&mut journal, DAY, &[10]);
    let place = project
        .directory
        .bodies_directory()
        .join("2026-12-23/2.txt");
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(&place, "written beforehand").unwrap();
    let reference = journal
        .append_with_body(agent_message_at("2026-12-23T11:00:00Z"), b"second")
        .unwrap()
        .body
        .unwrap();
    assert_eq!(
        kinds(&journal.take_the_events_about_the_findings()),
        [found_in(reference.as_str(), 1, 0, &[])]
    );
    drop(journal);

    let mut reopened = project.open_journal_at(REOPENED_AT);
    assert_eq!(reopened.read_body(&reference).unwrap(), b"second");
    fs::write(&place, "changed").unwrap();
    assert!(reopened.read_body(&reference).is_err());
    reopened
        .put_in_order_what_reading_noticed(time(REOPENED_AT))
        .unwrap();

    assert_eq!(
        kinds(&reopened.take_the_events_about_the_findings()),
        [found_in(reference.as_str(), 1, 0, &[2])]
    );
    assert_eq!(
        fs::read_to_string(place.with_extension("foreign")).unwrap(),
        "written beforehand"
    );
    assert_eq!(
        fs::read_to_string(place.with_extension("foreign.2")).unwrap(),
        "changed"
    );
}

#[test]
fn text_left_by_a_crash_before_its_event_is_not_a_finding() {
    let project = ProjectOnDisk::create();
    let mut journal = project.open_journal_at(OPENED_AT);
    journal
        .append_with_body(agent_message_at("2026-12-23T10:00:00Z"), b"first")
        .unwrap();
    drop(journal);
    fs::write(
        project
            .directory
            .bodies_directory()
            .join("2026-12-23/2.txt"),
        "half of a te",
    )
    .unwrap();

    let mut reopened = project.open_journal_at(REOPENED_AT);
    let second = reopened
        .append_with_body(agent_message_at("2026-12-23T19:00:00Z"), b"second")
        .unwrap();

    assert_eq!(
        reopened.read_body(&second.body.unwrap()).unwrap(),
        b"second"
    );
    assert!(reopened.take_the_events_about_the_findings().is_empty());
}

#[test]
fn history_that_lay_in_the_journal_before_it_was_begun_is_foreign_even_with_a_ledger() {
    let project = ProjectOnDisk::create();
    let mut forged = project.open_journal_at(OPENED_AT);
    append_daemon_started(&mut forged, OPENED_AT);
    append_messages(&mut forged, DAY, &[10]);
    append_messages(&mut forged, NEXT_DAY, &[10]);
    drop(forged);
    let lines_of_the_day = lines_of(&project.day_file(DAY));

    let begun = Journal::begin(&project.directory, time(REOPENED_AT)).unwrap();

    let events = begun.read_after(0).unwrap();
    assert_eq!(
        kinds(&events),
        [
            found_in("2026-12-24.ledger", 1, 0, &[]),
            found_in("2026-12-24.jsonl", 1, 0, &[]),
            found_in("2026-12-23.ledger", 2, 0, &[]),
            found_in_the_day_file(2, 0),
        ]
    );
    for line in lines_of_the_day {
        assert!(foreign_lines_of(&project, DAY).contains(&line), "{line}");
    }
    drop(begun);
    assert_eq!(
        project
            .open_journal_at("2026-12-25T09:00:00Z")
            .read_after(0)
            .unwrap(),
        events
    );
}
