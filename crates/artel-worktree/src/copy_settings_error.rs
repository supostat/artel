use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CopySettingsError {
    #[error("field `worktree.{key}` is not known")]
    UnknownKey { key: String },
    #[error("field `worktree.{key}` must be {expected}")]
    InvalidValue {
        key: &'static str,
        expected: &'static str,
    },
}
