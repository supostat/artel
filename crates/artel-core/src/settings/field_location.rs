use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldLocation {
    file: PathBuf,
    field: String,
}

impl FieldLocation {
    pub(super) fn new(file: &Path, field: impl Into<String>) -> Self {
        Self {
            file: file.to_owned(),
            field: field.into(),
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn field(&self) -> &str {
        &self.field
    }
}

impl fmt::Display for FieldLocation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "field `{}` of {}",
            self.field,
            self.file.display()
        )
    }
}
