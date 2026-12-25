use super::{FailedCommand, TestCountProblem};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestCountFinding {
    pub problem: TestCountProblem,
    pub follows_an_uncounted_sync: bool,
}

impl TestCountFinding {
    pub(crate) fn description(&self) -> String {
        let problem = self.problem.description();
        if self.follows_an_uncounted_sync {
            format!(
                "{problem}. The tests were not counted right after a sync with the main branch, \
                 so its changes may be the cause"
            )
        } else {
            problem
        }
    }

    pub(super) fn failed_count(self) -> Option<FailedCommand> {
        match self.problem {
            TestCountProblem::Fewer { .. } => None,
            TestCountProblem::Unknown(failed_count) => Some(failed_count),
        }
    }
}
