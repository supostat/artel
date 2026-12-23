use thiserror::Error;

#[derive(Debug, Error)]
#[error("binary `{binary}` of package `{package}` could not be built: {reason}")]
pub struct WorkspaceBinaryError {
    pub(crate) package: String,
    pub(crate) binary: String,
    pub(crate) reason: String,
}
