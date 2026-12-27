use artel_proto::StepLeave;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingLeave {
    Requested(StepLeave),
    ChecksBeforeTheSkip,
}
