use artel_proto::StackMoment;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedStackState {
    pub number: u64,
    pub moment: StackMoment,
}
