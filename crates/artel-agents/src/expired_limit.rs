#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExpiredLimit {
    Turn,
    Silence,
    AnswerToCancel,
}
