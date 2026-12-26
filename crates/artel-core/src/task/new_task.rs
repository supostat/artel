use super::Continuation;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTask {
    pub number: u64,
    pub title: String,
    pub existing_branch: Option<String>,
    pub continuation: Option<Continuation>,
}
