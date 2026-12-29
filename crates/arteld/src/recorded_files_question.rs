use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedFilesQuestion {
    pub at_work: BTreeSet<String>,
    pub accepted_revision: String,
}
