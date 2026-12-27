use artel_core::environment::output_with_a_hint;

pub struct FinishedCommand {
    pub command: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub tests: Option<u64>,
    pub duration_milliseconds: u64,
    pub printed: String,
    pub hint: Option<String>,
}

impl FinishedCommand {
    pub fn output(&self) -> String {
        output_with_a_hint(&self.printed, self.hint.as_deref())
    }
}
