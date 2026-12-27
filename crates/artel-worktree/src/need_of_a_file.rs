#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeedOfAFile {
    SampleInGit { sample: String },
    MentionedIn { file: String },
}
