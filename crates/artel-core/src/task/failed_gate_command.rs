use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedGateCommand {
    pub command: String,
    pub exit_code: Option<i32>,
    pub output: Option<BodyReference>,
}
