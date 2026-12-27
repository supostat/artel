use super::test_count::TestCount;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BranchCheckAfterTheGate {
    Due,
    Running { test_count: Option<TestCount> },
}
