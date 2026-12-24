use super::test_count::TestCount;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct StepCheck {
    pub(super) commit: Option<String>,
    pub(super) protected_files: Vec<String>,
    pub(super) test_count: Option<TestCount>,
}
