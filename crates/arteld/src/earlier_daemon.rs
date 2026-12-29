use std::collections::BTreeSet;

use artel_proto::Event;
use jiff::Timestamp;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::recorded_files_question::RecordedFilesQuestion;
use crate::traces_of_the_earlier_daemon::{LastSignOfTheDaemon, TracesOfTheEarlierDaemon};

#[derive(Default)]
pub struct EarlierDaemon {
    pub accepted: Option<AcceptedOnRecord>,
    pub files_question: Option<RecordedFilesQuestion>,
    pub launched: BTreeSet<String>,
    stopped_after_its_processes: bool,
}

impl EarlierDaemon {
    pub fn recorded_in(events_of_the_journals: &[Vec<Event>]) -> Self {
        let traces: Vec<TracesOfTheEarlierDaemon> = events_of_the_journals
            .iter()
            .map(|events| TracesOfTheEarlierDaemon::left_in(events))
            .collect();
        Self {
            accepted: latest(traces.iter().map(|traces| &traces.accepted)).flatten(),
            files_question: latest(traces.iter().map(|traces| &traces.files_question)).flatten(),
            stopped_after_its_processes: latest(traces.iter().map(|traces| &traces.last_sign))
                == Some(LastSignOfTheDaemon::Stopped),
            launched: traces
                .into_iter()
                .flat_map(|traces| traces.launched)
                .collect(),
        }
    }

    pub fn left_nobody_who_could_change_the_files(&self) -> bool {
        self.stopped_after_its_processes || self.launched.is_empty()
    }
}

fn latest<'traces, Trace: Clone + 'traces>(
    dated_traces: impl Iterator<Item = &'traces Option<(Timestamp, Trace)>>,
) -> Option<Trace> {
    dated_traces
        .flatten()
        .max_by_key(|(time, _)| *time)
        .map(|(_, trace)| trace.clone())
}
