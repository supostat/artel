#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOfWork {
    Allowed,
    WaitsForAnAnswerAboutFiles,
    WaitsForAnAnswerAboutTheJournal { found: u64 },
    WaitsForAnAnswerAboutProcesses,
}

impl StartOfWork {
    pub fn waits_for_an_answer_about_the_event(self, sequence_number: u64) -> bool {
        matches!(self, Self::WaitsForAnAnswerAboutTheJournal { found } if sequence_number < found)
    }
}
