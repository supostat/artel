#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoneSync {
    pub conflicting_files: Vec<String>,
    pub timed_out: bool,
    pub output: String,
}
