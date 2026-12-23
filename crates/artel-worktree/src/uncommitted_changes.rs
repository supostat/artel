#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UncommittedChanges {
    Keep,
    Discard,
}
