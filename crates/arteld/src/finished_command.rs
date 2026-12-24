pub struct FinishedCommand {
    pub command: String,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub tests: Option<u64>,
    pub duration_milliseconds: u64,
    pub output: String,
}
