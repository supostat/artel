use std::fmt::{self, Display, Formatter};

use artel_agents::LaunchOwner;

use crate::process_on_record::ProcessOnRecord;

pub struct Survivor<'record> {
    pub process: &'record ProcessOnRecord,
    pub name: String,
    pub owner: Option<&'record LaunchOwner>,
}

impl Display for Survivor<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let ProcessOnRecord { pid, started_at } = self.process;
        write!(
            formatter,
            "process {pid} ({}), started {started_at}, ",
            self.name
        )?;
        match self.owner {
            Some(owner) => write!(formatter, "named as {owner}"),
            None => write!(formatter, "named without a task"),
        }
    }
}
