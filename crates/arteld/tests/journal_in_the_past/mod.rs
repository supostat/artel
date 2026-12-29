use std::fs;
use std::path::Path;

use jiff::{SignedDuration, Timestamp};

use crate::task_stage::TaskStage;

const FIELDS_WITH_A_MOMENT: [&str; 2] = ["time", "next_turn_at"];

pub fn turn_the_journals_back_by(seconds: i64, stage: &TaskStage) {
    for project in fs::read_dir(stage.stage.data_directory().join("projects")).unwrap() {
        let journal_directory = project.unwrap().path().join("journal");
        turn_the_journal_back_by(seconds, &journal_directory);
    }
}

fn turn_the_journal_back_by(seconds: i64, journal_directory: &Path) {
    for entry in fs::read_dir(journal_directory).unwrap() {
        let file = entry.unwrap().path();
        let earlier_lines: String = fs::read_to_string(&file)
            .unwrap()
            .lines()
            .map(|line| match line.split_once(' ') {
                Some((sha256_of_the_text, line)) if is_a_ledger(&file) => {
                    format!(
                        "{sha256_of_the_text} {}",
                        line_written_earlier(line, seconds)
                    )
                }
                _ => line_written_earlier(line, seconds),
            })
            .collect();
        fs::write(&file, earlier_lines).unwrap();
    }
}

fn is_a_ledger(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| extension == "ledger")
}

fn line_written_earlier(line: &str, seconds: i64) -> String {
    let mut event: serde_json::Value = serde_json::from_str(line).unwrap();
    for field in FIELDS_WITH_A_MOMENT {
        if let Some(moment) = event.get_mut(field) {
            let written_at: Timestamp = moment.as_str().unwrap().parse().unwrap();
            *moment = (written_at - SignedDuration::from_secs(seconds))
                .to_string()
                .into();
        }
    }
    format!("{event}\n")
}

pub fn leave_without_the_daemon_for(seconds: i64, stage: &mut TaskStage) {
    stage.kill_daemon();
    turn_the_journals_back_by(seconds, stage);
    stage.start_daemon_again();
}
