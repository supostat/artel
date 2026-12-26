use crate::step_summary::StepSummary;

pub struct EarlierTask {
    pub number: u64,
    pub summaries_of_passed_steps: Vec<StepSummary>,
}
