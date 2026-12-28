use artel_proto::RemovedCopy;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovalByTerm {
    pub event: u64,
    pub removed_copy: RemovedCopy,
}
