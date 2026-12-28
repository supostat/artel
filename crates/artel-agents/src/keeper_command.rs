use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeeperCommand {
    pub program: PathBuf,
    pub arguments: Vec<String>,
}
