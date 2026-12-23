use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BodyReference(String);

impl BodyReference {
    pub fn new(path_inside_body_store: impl Into<String>) -> Self {
        Self(path_inside_body_store.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
