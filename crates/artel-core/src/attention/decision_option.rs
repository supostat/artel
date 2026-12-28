#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionOption {
    pub id: String,
    pub label: String,
}

impl DecisionOption {
    pub const APPROVE: &'static str = "approve";
    pub const ACCEPT: &'static str = "accept";
    pub const REJECT: &'static str = "reject";
    pub const CONTINUE: &'static str = "continue";
    pub const REBASE: &'static str = "rebase";
    pub const MERGE: &'static str = "merge";
    pub const RETRY: &'static str = "retry";
    pub const CANCEL: &'static str = "cancel";
    pub const ABANDON: &'static str = "abandon";

    pub(crate) fn new(id: &str, label: impl Into<String>) -> Self {
        Self {
            id: id.to_owned(),
            label: label.into(),
        }
    }
}
