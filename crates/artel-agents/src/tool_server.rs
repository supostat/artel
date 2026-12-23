use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolServer {
    pub name: String,
    pub program: PathBuf,
    pub arguments: Vec<String>,
}
