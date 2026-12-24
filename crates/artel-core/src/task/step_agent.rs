#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepAgent {
    pub(super) name: String,
    pub(super) stands_in_for_a_refused_agent: bool,
}
