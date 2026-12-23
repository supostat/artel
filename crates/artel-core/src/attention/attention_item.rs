use super::AttentionMatter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttentionItem {
    pub task: u64,
    pub number: u64,
    pub step: Option<String>,
    pub matter: AttentionMatter,
}
