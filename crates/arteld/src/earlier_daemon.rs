use std::collections::{BTreeMap, BTreeSet};
use std::iter;

use artel_core::daemon_record::AcceptedSettings;
use artel_core::settings::SharedSettings;
use artel_proto::Event;
use jiff::Timestamp;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::recorded_files_question::RecordedFilesQuestion;
use crate::traces_of_the_earlier_daemon::{LastSignOfTheDaemon, TracesOfTheEarlierDaemon};
use crate::unverified_journal::UnverifiedJournal;

const SOMEBODY_NO_JOURNAL_TELLS_ABOUT: &str = "somebody no journal tells about";

pub struct EarlierDaemon {
    pub accepted: Option<AcceptedOnRecord>,
    pub files_question: Option<RecordedFilesQuestion>,
    accepted_in_the_journals: Option<AcceptedOnRecord>,
    launched: BTreeSet<String>,
    noted_by_their_keepers: BTreeSet<String>,
    unknown_processes: BTreeSet<String>,
    projects_with_a_journal: BTreeSet<String>,
    projects_with_an_unverified_journal: BTreeSet<String>,
    projects_without_a_journal: BTreeSet<String>,
    its_projects_are_unknown: bool,
    projects_it_served_beside_an_unverified_journal: BTreeSet<String>,
    stopped_after_its_processes: bool,
}

impl EarlierDaemon {
    pub fn recorded_in(
        events_of_the_journals: &BTreeMap<String, Vec<Event>>,
        accepted_settings: Option<AcceptedSettings>,
        projects_without_a_journal: Vec<String>,
        agents_noted_by_their_keepers: BTreeSet<String>,
        unknown_processes_that_run_now: BTreeSet<String>,
    ) -> Self {
        let traces: BTreeMap<&String, TracesOfTheEarlierDaemon> = events_of_the_journals
            .iter()
            .map(|(project, events)| (project, TracesOfTheEarlierDaemon::left_in(events)))
            .collect();
        let accepted_by_the_mark = accepted_settings.map(AcceptedOnRecord::told_by_the_mark);
        let accepted_in_the_journals = || traces.values().map(|traces| &traces.accepted);
        Self {
            accepted: latest(accepted_in_the_journals().chain(iter::once(&accepted_by_the_mark))),
            accepted_in_the_journals: latest(accepted_in_the_journals()),
            files_question: latest(traces.values().map(|traces| &traces.files_question)).flatten(),
            stopped_after_its_processes: latest(traces.values().map(|traces| &traces.last_sign))
                == Some(LastSignOfTheDaemon::Stopped),
            projects_with_a_journal: events_of_the_journals.keys().cloned().collect(),
            projects_with_an_unverified_journal: traces
                .iter()
                .filter(|(_, traces)| traces.may_hide_somebody)
                .map(|(project, _)| (*project).clone())
                .collect(),
            projects_without_a_journal: projects_without_a_journal.into_iter().collect(),
            its_projects_are_unknown: false,
            projects_it_served_beside_an_unverified_journal: traces
                .iter()
                .filter(|(_, traces)| traces.show_work_beside_an_unverified_journal())
                .map(|(project, _)| (*project).clone())
                .collect(),
            unknown_processes: traces
                .values()
                .flat_map(|traces| traces.unknown_processes.iter().cloned())
                .chain(unknown_processes_that_run_now)
                .collect(),
            launched: traces
                .into_values()
                .flat_map(|traces| traces.launched)
                .collect(),
            noted_by_their_keepers: agents_noted_by_their_keepers,
        }
    }

    pub fn that_served(self, settings: &SharedSettings) -> Self {
        let served: BTreeSet<String> = settings
            .projects()
            .map(|registered| registered.name().to_owned())
            .collect();
        let projects_without_a_journal = if served.is_empty() {
            BTreeSet::new()
        } else {
            let served_without_a_journal = &served - &self.projects_with_a_journal;
            &self.projects_without_a_journal | &served_without_a_journal
        };
        Self {
            projects_it_served_beside_an_unverified_journal: &self
                .projects_it_served_beside_an_unverified_journal
                & &served,
            projects_without_a_journal,
            ..self
        }
    }

    pub fn that_served_unknown_projects(self) -> Self {
        Self {
            its_projects_are_unknown: true,
            ..self
        }
    }

    pub fn at_work(&self) -> BTreeSet<String> {
        let outlived_any_stop = hidden_in(&self.projects_it_served_beside_an_unverified_journal)
            .chain(self.noted_by_their_keepers.iter().cloned())
            .chain(self.unknown_processes.iter().cloned());
        if self.stopped_after_its_processes {
            return outlived_any_stop.collect();
        }
        outlived_any_stop
            .chain(hidden_in(&self.projects_with_an_unverified_journal))
            .chain(hidden_in(&self.projects_without_a_journal))
            .chain(self.launched.iter().cloned())
            .chain(
                self.its_projects_are_unknown
                    .then(|| SOMEBODY_NO_JOURNAL_TELLS_ABOUT.to_owned()),
            )
            .collect()
    }

    pub fn left_nobody_who_could_change_the_files(&self) -> bool {
        self.at_work().is_empty()
    }

    fn left_an_unverified_journal(&self) -> bool {
        !self.projects_with_an_unverified_journal.is_empty()
            || !self.projects_without_a_journal.is_empty()
    }

    pub fn accepted_in_every_journal(&self) -> Option<&AcceptedOnRecord> {
        self.accepted_in_the_journals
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
