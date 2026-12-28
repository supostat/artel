use artel_proto::StepLeave;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingLeave {
    Skip { unmet_condition: Option<String> },
    ChecksBeforeTheSkip { unmet_condition: Option<String> },
    Return { to: String, remark: Option<String> },
}

impl PendingLeave {
    pub(super) fn asked_by_the_human(leave: &StepLeave) -> Self {
        match leave.clone() {
            StepLeave::Skip => Self::Skip {
                unmet_condition: None,
            },
            StepLeave::Return { to, remark } => Self::Return { to, remark },
        }
    }
}
