use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FailedEngagement {
    pub(super) reason: String,
    pub(super) rejections: Option<BodyReference>,
}
