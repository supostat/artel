use artel_proto::SyncMethod;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SyncAfterCheck {
    AsDecided,
    ByTheChosenMethod(SyncMethod),
    DoneAlready,
}
