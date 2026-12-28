use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedCommand {
    pub command: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output: Option<BodyReference>,
}

const EXIT_CODE_OF_AN_UNMET_CONDITION: i32 = 1;

impl FailedCommand {
    pub fn leaves_the_condition_unmet(&self) -> bool {
        self.exit_code == Some(EXIT_CODE_OF_AN_UNMET_CONDITION)
    }

    pub fn failure(&self) -> String {
        if self.timed_out {
            return format!(
                "`{}` was stopped because it ran longer than its time limit",
                self.command
            );
        }
        match self.exit_code {
            Some(0) => format!("`{}` did not print one whole number", self.command),
            Some(exit_code) => format!("`{}` exited with code {exit_code}", self.command),
            None => format!("`{}` was terminated by a signal", self.command),
        }
    }
}
