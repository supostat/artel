use super::Remark;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rework {
    pub rejected_step: String,
    pub remarks: Vec<Remark>,
}
