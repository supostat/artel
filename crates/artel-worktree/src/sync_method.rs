const SETTINGS_OF_EVERY_SYNC: [&str; 6] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "maintenance.auto=false",
    "-c",
    "rerere.enabled=false",
];
const REBASE: [&str; 10] = [
    "-c",
    "rebase.updateRefs=false",
    "-c",
    "rebase.autoStash=false",
    "-c",
    "rebase.rebaseMerges=false",
    "-c",
    "commit.cleanup=verbatim",
    "rebase",
    "--quiet",
];
const MERGE: [&str; 7] = [
    "-c",
    "merge.autoStash=false",
    "merge",
    "--no-edit",
    "--commit",
    "--no-squash",
    "--ff",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMethod {
    Rebase,
    Merge,
}

impl SyncMethod {
    pub(crate) fn git_arguments(self, main_commit: &str) -> Vec<&str> {
        let own_arguments: &[&str] = match self {
            Self::Rebase => &REBASE,
            Self::Merge => &MERGE,
        };
        [&SETTINGS_OF_EVERY_SYNC, own_arguments, &[main_commit]].concat()
    }
}
