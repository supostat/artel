use artel_proto::MeasuredCommand;

pub struct MeasuredRun {
    pub command: MeasuredCommand,
    pub printed: String,
    pub hint: Option<String>,
}
