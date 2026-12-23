#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyState {
    Unprepared,
    Ready,
    SetupFailed,
    Folded,
}
