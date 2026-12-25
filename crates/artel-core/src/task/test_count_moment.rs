use artel_proto::SyncMethod;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TestCountMoment {
    AfterTheGate,
    BeforeTheSync {
        method: SyncMethod,
        main_commit: String,
    },
    AfterTheSync {
        main_commit: String,
        tests_before: u64,
    },
}
