#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MisplacedCopy {
    OnAnotherBranch(String),
    OnNoBranch,
}
