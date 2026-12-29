use std::collections::BTreeMap;

use jiff::civil::Date;

use super::known_event::KnownEvent;

pub(super) struct VerifiedJournal {
    pub(super) days: BTreeMap<Date, Vec<KnownEvent>>,
    pub(super) day_of_the_last_write: Option<Date>,
}
