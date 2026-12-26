use super::Remark;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continuation {
    pub task: u64,
    pub remarks: Vec<Remark>,
}
