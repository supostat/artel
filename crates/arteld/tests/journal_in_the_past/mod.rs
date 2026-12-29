#![allow(dead_code)]

use std::fs;
use std::path::Path;

use artel_proto::Event;
use jiff::{SignedDuration, Timestamp};

use crate::daemon_stage::DaemonStage;
use crate::task_stage::TaskStage;

const FIELDS_WITH_A_MOMENT: [&str; 2] = ["time", "next_turn_at"];

pub fn turn_the_journals_back_by(seconds: i64, stage: &TaskStage) {
    for project in fs::read_dir(stage.stage.data_directory().join("projects")).unwrap() {
        let project_directory = project.unwrap().path();
        let project = project_directory.file_name().unwrap().to_str().unwrap();
        turn_the_journal_back_by(seconds, project, &project_directory, &stage.stage);
    }
}

fn turn_the_journal_back_by(
    seconds: i64,
    project: &str,
    project_directory: &Path,
    stage: &DaemonStage,
) {
    let journal = stage.open_journal_of(project);
    let events_with_their_texts: Vec<(Event, Option<Vec<u8>>)> = journal
        .read_after(0)
        .unwrap()
        .into_iter()
        .map(|event| {
            let text = event
                .body
                .as_ref()
                .map(|reference| journal.read_body(reference).unwrap());
            (event, text)
        })
        .collect();
    drop(journal);
    fs::remove_dir_all(project_directory.join("journal")).unwrap();
    remove_if_present(&project_directory.join("bodies"));

    let mut journal_in_the_past = stage.begin_journal_of(project);
    for (event, text) in events_with_their_texts {
        let occurrence = event_written_earlier(&event, seconds).occurrence;
        let written = match text {
            Some(text) => journal_in_the_past.append_with_body(occurrence, &text),
            None => journal_in_the_past.append(occurrence),
        };
        assert_eq!(written.unwrap().sequence_number, event.sequence_number);
    }
}

fn event_written_earlier(event: &Event, seconds: i64) -> Event {
    let mut fields = serde_json::to_value(event).unwrap();
    for field in FIELDS_WITH_A_MOMENT {
        if let Some(moment) = fields.get_mut(field) {
            let written_at: Timestamp = moment.as_str().unwrap().parse().unwrap();
            *moment = (written_at - SignedDuration::from_secs(seconds))
                .to_string()
                .into();
        }
    }
    serde_json::from_value(fields).unwrap()
}

fn remove_if_present(directory: &Path) {
    if directory.exists() {
        fs::remove_dir_all(directory).unwrap();
    }
}

pub fn leave_without_the_daemon_for(seconds: i64, stage: &mut TaskStage) {
    stage.kill_daemon();
    turn_the_journals_back_by(seconds, stage);
    stage.start_daemon_again();
}
