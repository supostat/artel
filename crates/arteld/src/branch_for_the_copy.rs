use artel_proto::ContinuedTask;

pub enum BranchForTheCopy {
    New {
        title: String,
    },
    Existing {
        name: String,
        continues: Option<ContinuedTask>,
    },
}
