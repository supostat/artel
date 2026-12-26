use artel_core::task::Remark;

use crate::earlier_task::EarlierTask;

pub struct ContinuedWork {
    pub task: u64,
    pub remarks: Vec<Remark>,
    pub earlier_tasks: Vec<EarlierTask>,
}
