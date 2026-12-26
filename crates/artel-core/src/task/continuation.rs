use artel_proto::ContinuedTask;

use super::Remark;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Continuation {
    pub continues: ContinuedTask,
    pub remarks: Vec<Remark>,
}
