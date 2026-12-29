use std::collections::{BTreeMap, BTreeSet};

use artel_proto::Event;
use jiff::Timestamp;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::recorded_files_question::RecordedFilesQuestion;
use crate::traces_of_the_earlier_daemon::{LastSignOfTheDaemon, TracesOfTheEarlierDaemon};

pub struct EarlierDaemon {
    pub accepted: Option<AcceptedOnRecord>,
    pub files_question: Option<RecordedFilesQuestion>,
    launched: BTreeSet<String>,
    projects_with_an_unverified_journal: BTreeSet<String>,
    stopped_after_its_processes: bool,
}

impl EarlierDaemon {
    pub fn recorded_in(
        events_of_the_journals: &BTreeMap<String, Vec<Event>>,
        projects_without_a_journal: &[String],
    ) -> Self {
        let traces: BTreeMap<&String, TracesOfTheEarlierDaemon> = events_of_the_journals
            .iter()
            .map(|(project, events)| (project, TracesOfTheEarlierDaemon::left_in(events)))
            .collect();
        Self {
            accepted: latest(traces.values().map(|traces| &traces.accepted)).or_else(|| {
                latest(
                    traces
                        .values()
                        .map(|traces| &traces.accepted_in_unverified_lines),
                )
            }),
            files_question: latest(traces.values().map(|traces| &traces.files_question)).flatten(),
            stopped_after_its_processes: latest(traces.values().map(|traces| &traces.last_sign))
                == Some(LastSignOfTheDaemon::Stopped),
            projects_with_an_unverified_journal: traces
                .iter()
                .filter(|(_, traces)| traces.may_hide_somebody)
                .map(|(project, _)| *project)
                .chain(projects_without_a_journal)
                .cloned()
                .collect(),
            launched: traces
                .into_values()
                .flat_map(|traces| traces.launched)
                .collect(),
        }
    }

    pub fn at_work(&self) -> BTreeSet<String> {
        let hidden = self
            .projects_with_an_unverified_journal
            .iter()
            .map(|project| {
                format!("somebody the unverified journal of project `{project}` may hide")
            });
        self.launched.iter().cloned().chain(hidden).collect()
    }

    pub fn left_nobody_who_could_change_the_files(&self) -> bool {
        self.stopped_after_its_processes || self.at_work().is_empty()
    }

    pub fn left_an_unverified_journal(&self) -> bool {
        !self.projects_with_an_unverified_journal.is_empty()
    }

    pub fn accepted_in_every_journal(&self) -> Option<&AcceptedOnRecord> {
        self.accepted
            .as_ref()
            .filter(|_| !self.left_an_unverified_journal())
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
