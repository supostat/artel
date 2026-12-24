use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedGateCommand {
    pub command: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output: Option<BodyReference>,
}

impl FailedGateCommand {
    pub(crate) fn failure(&self) -> String {
        if self.timed_out {
            return format!(
                "`{}` was stopped because it ran longer than its time limit",
                self.command
            );
        }
        match self.exit_code {
            Some(exit_code) => format!("`{}` exited with code {exit_code}", self.command),
            None => format!("`{}` was terminated by a signal", self.command),
        }
    }
}
