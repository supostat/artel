use std::collections::BTreeSet;

use artel_agents::LaunchOwner;
use artel_core::daemon_record::{KeeperNote, LostKeeperNotes};

const SOMEBODY_AN_UNREADABLE_NOTE_TELLS_ABOUT: &str =
    "somebody an unreadable note of a keeper tells about";

pub fn agent_told_by(note: &KeeperNote) -> String {
    LaunchOwner::AgentOfTheTask {
        task: note.task.clone(),
        agent: note.agent.clone(),
    }
    .to_string()
}

pub fn agents_told_by(notes: &LostKeeperNotes) -> BTreeSet<String> {
    let somebody_unreadable = notes
        .unreadable()
        .next()
        .map(|_| SOMEBODY_AN_UNREADABLE_NOTE_TELLS_ABOUT.to_owned());
    notes
        .readable()
        .iter()
        .map(agent_told_by)
        .chain(somebody_unreadable)
        .collect()
}
