#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TeardownEnd {
    Passed,
    Failed { exit_code: Option<i32> },
    TimedOut,
}

impl TeardownEnd {
    pub fn recorded_as(exit_code: Option<i32>, timed_out: bool) -> Self {
        match exit_code {
            _ if timed_out => Self::TimedOut,
            Some(0) => Self::Passed,
            _ => Self::Failed { exit_code },
        }
    }

    pub fn problem(self) -> Option<String> {
        match self {
            Self::Passed => None,
            Self::Failed {
                exit_code: Some(exit_code),
            } => Some(format!(
                "the teardown of the working copy ended with exit code {exit_code}"
            )),
            Self::Failed { exit_code: None } => {
                Some("the teardown of the working copy did not run to its end".to_owned())
            }
            Self::TimedOut => {
                Some("the teardown of the working copy ran longer than its time limit".to_owned())
            }
        }
    }
}
