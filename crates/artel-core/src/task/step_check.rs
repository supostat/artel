#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StepCheck {
    pub(super) commit: String,
    pub(super) protected_files: Vec<String>,
}
