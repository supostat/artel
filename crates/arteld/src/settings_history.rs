use artel_core::data_directory::ConfigRevision;
use artel_proto::Event;
use jiff::Timestamp;

#[derive(Default)]
pub struct SettingsHistory {
    last_revision: Option<SeenRevision>,
}

struct SeenRevision {
    commit: String,
    first_seen_at: Timestamp,
}

impl SettingsHistory {
    pub fn of(events: &[Event]) -> Self {
        let mut history = Self::default();
        for event in events {
            history.apply(event);
        }
        history
    }

    pub fn apply(&mut self, event: &Event) {
        let Some(commit) = &event.occurrence.config_revision else {
            return;
        };
        if self
            .last_revision
            .as_ref()
            .is_none_or(|last_revision| last_revision.commit != *commit)
        {
            self.last_revision = Some(SeenRevision {
                commit: commit.clone(),
                first_seen_at: event.occurrence.time,
            });
        }
    }

    pub fn first_sight_of(&self, revision: &ConfigRevision) -> Option<Timestamp> {
        self.last_revision
            .as_ref()
            .filter(|last_revision| last_revision.commit == revision.commit())
            .map(|last_revision| last_revision.first_seen_at)
    }
}
