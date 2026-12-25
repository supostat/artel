use artel_proto::SyncMethod;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SyncDecision {
    pub(super) main_commit: String,
    pub(super) method: Option<SyncMethod>,
}

impl SyncDecision {
    pub(super) fn refusal_of(main_commit: String) -> Self {
        Self {
            main_commit,
            method: None,
        }
    }

    pub(super) fn is_a_refusal(&self) -> bool {
        self.method.is_none()
    }
}
