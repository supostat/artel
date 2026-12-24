#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit {
    pub commit: String,
    pub author: String,
    pub subject: String,
}

impl BranchCommit {
    pub(crate) const LOG_FORMAT: &'static str = "--format=%H%x00%an%x00%s";

    pub(crate) fn from_log_line(line: &str) -> Option<Self> {
        let mut fields = line.splitn(3, '\0');
        Some(Self {
            commit: fields.next()?.to_owned(),
            author: fields.next()?.to_owned(),
            subject: fields.next()?.to_owned(),
        })
    }
}
