pub struct CheckedStep {
    pub commit: String,
    pub protected_files: Vec<String>,
    pub uncommitted: Option<Vec<String>>,
}
