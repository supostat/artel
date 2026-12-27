use super::NeedOfAFile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeededFile {
    pub path: String,
    pub need: NeedOfAFile,
}
