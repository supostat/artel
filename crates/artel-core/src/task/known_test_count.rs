use std::collections::BTreeSet;

use artel_proto::AcceptedWork;

use super::test_count::TestCount;
use super::{TestCountFinding, TestCountProblem};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct KnownTestCount {
    tests: Option<u64>,
    main_commits_not_counted: BTreeSet<String>,
}

impl KnownTestCount {
    pub(super) fn taken_over_with(accepted_work: &AcceptedWork) -> Self {
        Self {
            tests: accepted_work.tests,
            main_commits_not_counted: accepted_work
                .main_commits_not_counted
                .iter()
                .cloned()
                .collect(),
        }
    }

    pub(super) fn accepted_with(&self, commit: Option<String>) -> AcceptedWork {
        AcceptedWork {
            commit,
            tests: self.tests,
            main_commits_not_counted: self.main_commits_not_counted.iter().cloned().collect(),
        }
    }

    pub(super) fn is_known(&self) -> bool {
        self.tests.is_some()
    }

    pub(super) fn accept(&mut self, test_count: &TestCount) {
        if let Some(tests) = test_count.known() {
            self.tests = Some(tests);
            self.main_commits_not_counted.clear();
        }
    }

    pub(super) fn move_with_the_sync(
        &mut self,
        main_commit: &str,
        tests_before: u64,
        after: &TestCount,
    ) {
        match (&mut self.tests, after) {
            (Some(tests), TestCount::Known(tests_after)) => {
                *tests = tests
                    .saturating_add(*tests_after)
                    .saturating_sub(tests_before);
                self.main_commits_not_counted.remove(main_commit);
            }
            _ => self.leave_the_sync_uncounted(main_commit),
        }
    }

    pub(super) fn leave_the_sync_uncounted(&mut self, main_commit: &str) {
        self.main_commits_not_counted.insert(main_commit.to_owned());
    }

    pub(super) fn forget_the_sync_that_was_refused(&mut self, main_commit: &str) {
        self.main_commits_not_counted.remove(main_commit);
    }

    pub(super) fn finding_about(&self, test_count: &TestCount) -> Option<TestCountFinding> {
        let problem = match (test_count, self.tests) {
            (TestCount::Known(after), Some(before)) if *after < before => TestCountProblem::Fewer {
                before,
                after: *after,
            },
            (TestCount::Known(_), _) => return None,
            (TestCount::Unknown(failed_count), _) => {
                TestCountProblem::Unknown(failed_count.clone())
            }
        };
        Some(TestCountFinding {
            problem,
            follows_an_uncounted_sync: !self.main_commits_not_counted.is_empty(),
        })
    }
}
