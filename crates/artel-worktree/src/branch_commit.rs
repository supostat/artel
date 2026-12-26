use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchCommit {
    pub commit: String,
    pub author: String,
    pub subject: String,
    pub earlier: bool,
}

impl BranchCommit {
    pub(crate) const LOG_FORMAT: &'static str = "--format=%H%x00%an%x00%s";

    pub(crate) fn from_log_line(line: &str, made_by_the_task: &HashSet<String>) -> Option<Self> {
        let mut fields = line.splitn(3, '\0');
        let commit = fields.next()?;
        Some(Self {
            commit: commit.to_owned(),
            author: fields.next()?.to_owned(),
            subject: fields.next()?.to_owned(),
            earlier: !made_by_the_task.contains(commit),
        })
    }
}
