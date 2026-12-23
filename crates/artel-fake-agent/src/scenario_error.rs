use std::io;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ScenarioError {
    #[error("file could not be read: {source}")]
    Unreadable {
        #[source]
        source: io::Error,
    },
    #[error("file is not valid TOML: {source}")]
    NotToml {
        #[source]
        source: toml::de::Error,
    },
    #[error("field `{field}` is not known")]
    UnknownField { field: String },
    #[error("field `{field}` is missing")]
    MissingField { field: String },
    #[error("field `{field}` must be {expected}")]
    InvalidValue {
        field: String,
        expected: &'static str,
    },
}
