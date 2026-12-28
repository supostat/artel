use std::fs;
use std::path::Path;

use artel_proto::OperatorClient;
use jiff::{SignedDuration, Timestamp};

use crate::task_client::client_after_a_restart;
use crate::task_stage::TaskStage;

const FIELDS_WITH_A_MOMENT: [&str; 2] = ["time", "next_turn_at"];

fn turn_the_journals_back_by(seconds: i64, stage: &TaskStage) {
    for project in fs::read_dir(stage.stage.data_directory().join("projects")).unwrap() {
        let journal_directory = project.unwrap().path().join("journal");
        turn_the_journal_back_by(seconds, &journal_directory);
    }
}

fn turn_the_journal_back_by(seconds: i64, journal_directory: &Path) {
    for entry in fs::read_dir(journal_directory).unwrap() {
        let day_file = entry.unwrap().path();
        let earlier_lines: String = fs::read_to_string(&day_file)
            .unwrap()
            .lines()
            .map(|line| line_written_earlier(line, seconds))
            .collect();
        fs::write(&day_file, earlier_lines).unwrap();
    }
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

pub async fn client_after_seconds_without_the_daemon(
    stage: &mut TaskStage,
    seconds: i64,
) -> OperatorClient {
    stage.kill_daemon();
    turn_the_journals_back_by(seconds, stage);
    stage.start_daemon_again();
    client_after_a_restart(stage).await
}
