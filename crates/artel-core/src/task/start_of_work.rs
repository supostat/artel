#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartOfWork {
    Allowed,
    WaitsForAnAnswer,
}
