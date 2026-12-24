use super::FailedCommand;
use super::test_count::TestCount;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum BaseGate {
    Due {
        red_commands: Vec<FailedCommand>,
    },
    CountDue {
        red_commands: Vec<FailedCommand>,
        test_count: Option<TestCount>,
    },
    Red {
        red_commands: Vec<FailedCommand>,
        failed_count: Option<FailedCommand>,
    },
    Settled,
}

impl BaseGate {
    pub(super) fn not_run_yet(commands: &[String], counts_tests: bool) -> Self {
        if commands.is_empty() {
            Self::after_the_commands(Vec::new(), counts_tests)
        } else {
            Self::Due {
                red_commands: Vec::new(),
            }
        }
    }

    pub(super) fn after_the_commands(red_commands: Vec<FailedCommand>, counts_tests: bool) -> Self {
        if counts_tests {
            Self::CountDue {
                red_commands,
                test_count: None,
            }
        } else {
            Self::with_result(red_commands, None)
        }
    }

    pub(super) fn with_result(
        red_commands: Vec<FailedCommand>,
        failed_count: Option<FailedCommand>,
    ) -> Self {
        if red_commands.is_empty() && failed_count.is_none() {
            Self::Settled
        } else {
            Self::Red {
                red_commands,
                failed_count,
            }
        }
    }
}
