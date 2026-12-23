use artel_proto::BodyReference;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CopyState {
    Unprepared,
    Ready,
    SetupFailed {
        exit_code: Option<i32>,
        output: Option<BodyReference>,
    },
    Folded,
}
