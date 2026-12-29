use std::collections::{BTreeMap, BTreeSet};

use artel_core::settings::SharedSettings;
use artel_proto::Event;
use jiff::Timestamp;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::recorded_files_question::RecordedFilesQuestion;
use crate::traces_of_the_earlier_daemon::{LastSignOfTheDaemon, TracesOfTheEarlierDaemon};
use crate::unverified_journal::UnverifiedJournal;

pub struct EarlierDaemon {
    pub accepted: Option<AcceptedOnRecord>,
    pub files_question: Option<RecordedFilesQuestion>,
    launched: BTreeSet<String>,
    projects_with_an_unverified_journal: BTreeSet<String>,
    projects_it_served_beside_an_unverified_journal: BTreeSet<String>,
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
            projects_it_served_beside_an_unverified_journal: traces
                .iter()
                .filter(|(_, traces)| traces.show_work_beside_an_unverified_journal())
                .map(|(project, _)| (*project).clone())
                .collect(),
            launched: traces
                .into_values()
                .flat_map(|traces| traces.launched)
                .collect(),
        }
    }

    pub fn with_questions_only_about_the_projects_of(self, settings: &SharedSettings) -> Self {
        let mut projects = self.projects_it_served_beside_an_unverified_journal;
        projects.retain(|project| settings.project(project).is_some());
        Self {
            projects_it_served_beside_an_unverified_journal: projects,
            ..self
        }
    }

    pub fn at_work(&self) -> BTreeSet<String> {
        let hidden_beside_it = hidden_in(&self.projects_it_served_beside_an_unverified_journal);
        if self.stopped_after_its_processes {
            return hidden_beside_it.collect();
        }
        hidden_beside_it
            .chain(hidden_in(&self.projects_with_an_unverified_journal))
            .chain(self.launched.iter().cloned())
            .collect()
    }

    pub fn left_nobody_who_could_change_the_files(&self) -> bool {
        self.at_work().is_empty()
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

fn hidden_in(projects: &BTreeSet<String>) -> impl Iterator<Item = String> {
    projects
        .iter()
        .map(|project| UnverifiedJournal::somebody_it_may_hide(project))
}

fn latest<'traces, Trace: Clone + 'traces>(
    dated_traces: impl Iterator<Item = &'traces Option<(Timestamp, Trace)>>,
) -> Option<Trace> {
    dated_traces
        .flatten()
        .max_by_key(|(time, _)| *time)
        .map(|(_, trace)| trace.clone())
}
