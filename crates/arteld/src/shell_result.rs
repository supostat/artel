pub struct ShellResult {
    pub exit_code: Option<i32>,
    pub tests: Option<u64>,
    pub output: String,
}
