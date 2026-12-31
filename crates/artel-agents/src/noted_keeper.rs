use artel_core::daemon_record::{KeeperNote, KeeperNotes};

use super::LostKeepers;

pub(crate) struct NotedKeeper {
    pub(crate) note: KeeperNote,
    pub(crate) notes: KeeperNotes,
    pub(crate) lost_keepers: LostKeepers,
}

impl NotedKeeper {
    pub(crate) fn is_still_noted(&self) -> bool {
        self.notes.hold(&self.note)
    }

    pub(crate) fn tell_that_it_is_lost(self) {
        self.lost_keepers.tell(self.note);
    }

    pub(crate) fn forget(self) {
        let _a_note_left_behind_tells_of_a_lost_keeper = self.notes.remove(&self.note);
    }
}
