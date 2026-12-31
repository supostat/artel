use std::thread;
use std::time::{Duration, Instant};

use artel_proto::EventKind;

use super::Daemon;
use crate::daemon_error::DaemonError;

const LONGEST_END_OF_THE_PROCESSES: Duration = Duration::from_secs(3);
const TIME_BETWEEN_LOOKS_AT_THE_PROCESSES: Duration = Duration::from_millis(20);

impl Daemon {
    pub fn stop(mut self) {
        self.launched_processes.launch_nobody_any_more();
        self.end_the_work_in_progress();
        let nobody_is_left = self.every_process_ends_in_time();
        let last_look = self.look_at_the_settings_for_the_last_time();
        self.put_every_day_of_the_journals_in_order();
        let recorded = last_look.and_then(|()| {
            self.begin_the_journals_that_appeared_by_themselves()?;
            let unknown_processes = self.unknown_processes();
            self.record_the_unknown_processes(unknown_processes)?;
            if nobody_is_left {
                self.record_in_every_journal(&EventKind::DaemonStopped, None)?;
            }
            Ok(())
        });
        if let Err(failure) = recorded {
            eprintln!("arteld: the stop is not recorded as a clean one: {failure}");
        }
    }

    fn end_the_work_in_progress(&mut self) {
        for check in self.running_readiness_checks.values() {
            check.abandon();
        }
        for run in self.tasks.values_mut() {
            run.end_the_work_in_progress();
        }
    }

    fn every_process_ends_in_time(&self) -> bool {
        let deadline = Instant::now() + LONGEST_END_OF_THE_PROCESSES;
        while !self.launched_processes.nobody_is_at_work() {
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(TIME_BETWEEN_LOOKS_AT_THE_PROCESSES);
        }
        true
    }

    fn begin_the_journals_that_appeared_by_themselves(&mut self) -> Result<(), DaemonError> {
        for project in self.data_directory.projects_with_a_journal()? {
            if !self.journals.contains_key(&project) {
                let begun_journal = self.begun_journal_of(&project)?;
                self.journals.insert(project, begun_journal);
            }
        }
        Ok(())
    }

    fn look_at_the_settings_for_the_last_time(&mut self) -> Result<(), DaemonError> {
        self.take_in_the_changes_of_the_settings()?;
        self.keep_the_accepted_shared_config()
    }
}
