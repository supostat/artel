pub enum BranchForTheCopy {
    New {
        title: String,
    },
    Existing {
        name: String,
        task_with_the_copy_to_replace: Option<u64>,
    },
}
