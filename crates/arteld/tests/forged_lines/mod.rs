#![allow(dead_code)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use artel_proto::{CopyScript, Event, EventKind, Occurrence, TaskOutcome};
use jiff::Timestamp;

use crate::daemon_stage::git;
use crate::task_stage::{PROJECT, TaskStage};

pub fn directory_of_the_journal(stage: &TaskStage, project: &str) -> PathBuf {
    stage
        .stage
        .data_directory()
        .join("projects")
        .join(project)
        .join("journal")
}

pub fn last_file_of_the_journal(stage: &TaskStage, extension: &str) -> PathBuf {
    fs::read_dir(directory_of_the_journal(stage, PROJECT))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|found| found == extension))
        .max()
        .unwrap()
}

pub fn write_into_the_last_file_of_the_journal(stage: &TaskStage, extension: &str, written: &str) {
    write!(
        File::options()
            .append(true)
            .open(last_file_of_the_journal(stage, extension))
            .unwrap(),
        "{written}"
    )
    .unwrap();
}

pub fn remove_the_ledger(stage: &TaskStage) {
    fs::remove_file(last_file_of_the_journal(stage, "ledger")).unwrap();
}

pub fn remove_the_record_of_the_end(stage: &TaskStage) {
    fs::remove_file(stage.stage.daemon_record().end_of_the_journal(PROJECT)).unwrap();
}

pub fn about_the_step(kind: EventKind) -> Occurrence {
    Occurrence {
        task: Some(1),
        step: Some("implement".to_owned()),
        ..about_the_project(kind)
    }
}

pub fn about_the_project(kind: EventKind) -> Occurrence {
    Occurrence::new(Timestamp::now(), kind)
}

pub fn agent_started(pid: u32, started_at: Timestamp) -> Occurrence {
    about_the_step(EventKind::AgentStarted { pid, started_at })
}

pub fn closed_as(outcome: TaskOutcome) -> EventKind {
    EventKind::TaskClosed {
        outcome,
        steps: 1,
        returns: 0,
        agent_milliseconds: 1000,
        human_wait_milliseconds: 1000,
    }
}

pub fn teardown_that_passed() -> EventKind {
    EventKind::CopyScriptFinished {
        script: CopyScript::Teardown,
        exit_code: Some(0),
        timed_out: false,
    }
}

pub fn all_at(time: Timestamp, forged: impl IntoIterator<Item = EventKind>) -> Vec<Occurrence> {
    forged
        .into_iter()
        .map(|kind| Occurrence {
            time,
            ..about_the_step(kind)
        })
        .collect()
}

pub fn save_the_copy_as_if_right_before_its_removal(stage: &TaskStage, copy: &Path) {
    let checkpoint = git(
        copy,
        &["commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "before"],
    );
    git(
        &stage.repository(),
        &[
            "update-ref",
            "refs/checkpoints/1/before-removal",
            &checkpoint,
        ],
    );
}

pub fn line_nobody_recorded(
    stage: &TaskStage,
    place_after_the_last: u64,
    occurrence: Occurrence,
) -> String {
    let last_number = stage.events().last().unwrap().sequence_number;
    let event = Event::new(
        last_number + place_after_the_last,
        PROJECT,
        occurrence,
        None,
    );
    serde_json::to_string(&event).unwrap()
}

pub fn forge(stage: &TaskStage, forged: impl IntoIterator<Item = Occurrence>) {
    let lines: String = (1..)
        .zip(forged)
        .map(|(place, occurrence)| format!("{}\n", line_nobody_recorded(stage, place, occurrence)))
        .collect();
    write_into_the_last_file_of_the_journal(stage, "jsonl", &lines);
    remove_the_ledger(stage);
    remove_the_record_of_the_end(stage);
}
