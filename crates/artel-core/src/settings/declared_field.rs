use std::path::{Path, PathBuf};

use toml::Value;

use super::copy_term::EXPECTED_COPY_TERM;
use super::time_limit::{EXPECTED_TIME_LIMIT, milliseconds_of};
use super::{CopyTerm, FieldLocation, FieldPlace, SettingsError, TableReader};

pub(crate) struct DeclaredField<'file> {
    file: &'file Path,
    name: String,
    value: Value,
}

impl<'file> DeclaredField<'file> {
    pub(super) fn new(file: &'file Path, name: String, value: Value) -> Self {
        Self { file, name, value }
    }

    pub(crate) fn location(&self) -> FieldLocation {
        FieldLocation::new(self.file, self.name.as_str())
    }

    pub(crate) fn is_table(&self) -> bool {
        self.value.is_table()
    }

    pub(crate) fn into_value(self) -> Value {
        self.value
    }

    pub(crate) fn into_text(self) -> Result<String, SettingsError> {
        match self.value {
            Value::String(text) => Ok(text),
            _ => Err(self.invalid("a string")),
        }
    }

    pub(crate) fn into_texts(self) -> Result<Vec<String>, SettingsError> {
        const EXPECTED: &str = "a list of strings";
        let location = self.location();
        let Value::Array(values) = self.value else {
            return Err(SettingsError::InvalidValue {
                location,
                expected: EXPECTED,
            });
        };
        values
            .into_iter()
            .map(|value| match value {
                Value::String(text) => Ok(text),
                _ => Err(SettingsError::InvalidValue {
                    location: location.clone(),
                    expected: EXPECTED,
                }),
            })
            .collect()
    }

    pub(crate) fn into_count(self) -> Result<u32, SettingsError> {
        const EXPECTED: &str = "a whole number from 0 to 4294967295";
        match self.value {
            Value::Integer(number) => u32::try_from(number).map_err(|_| self.invalid(EXPECTED)),
            _ => Err(self.invalid(EXPECTED)),
        }
    }

    pub(crate) fn into_milliseconds(self) -> Result<u64, SettingsError> {
        self.value
            .as_str()
            .and_then(milliseconds_of)
            .ok_or_else(|| self.invalid(EXPECTED_TIME_LIMIT))
    }

    pub(crate) fn into_copy_term(self) -> Result<CopyTerm, SettingsError> {
        self.value
            .as_integer()
            .and_then(CopyTerm::of_days)
            .ok_or_else(|| self.invalid(EXPECTED_COPY_TERM))
    }

    pub(crate) fn into_absolute_path(self) -> Result<PathBuf, SettingsError> {
        const EXPECTED: &str = "an absolute path";
        match &self.value {
            Value::String(text) if Path::new(text).is_absolute() => Ok(PathBuf::from(text)),
            _ => Err(self.invalid(EXPECTED)),
        }
    }

    pub(crate) fn into_section(
        self,
        place: Option<FieldPlace>,
    ) -> Result<TableReader<'file>, SettingsError> {
        match self.value {
            Value::Table(fields) => Ok(TableReader::new(self.file, self.name, place, fields)),
            _ => Err(self.invalid("a table")),
        }
    }

    pub(crate) fn into_section_list(
        self,
        place: Option<FieldPlace>,
    ) -> Result<Vec<TableReader<'file>>, SettingsError> {
        const EXPECTED: &str = "a list of tables";
        let location = self.location();
        let Value::Array(values) = self.value else {
            return Err(SettingsError::InvalidValue {
                location,
                expected: EXPECTED,
            });
        };
        values
            .into_iter()
            .zip(1..)
            .map(|(value, ordinal): (Value, usize)| match value {
                Value::Table(fields) => Ok(TableReader::new(
                    self.file,
                    format!("{}[{ordinal}]", self.name),
                    place,
                    fields,
                )),
                _ => Err(SettingsError::InvalidValue {
                    location: location.clone(),
                    expected: EXPECTED,
                }),
            })
            .collect()
    }

    fn invalid(&self, expected: &'static str) -> SettingsError {
        SettingsError::InvalidValue {
            location: self.location(),
            expected,
        }
    }
}
