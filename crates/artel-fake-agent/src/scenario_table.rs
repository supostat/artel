use toml::{Table, Value};

use super::ScenarioError;

pub(crate) struct ScenarioTable<'scenario> {
    path: String,
    table: &'scenario Table,
}

impl<'scenario> ScenarioTable<'scenario> {
    pub(crate) fn root(table: &'scenario Table) -> Self {
        Self {
            path: String::new(),
            table,
        }
    }

    pub(crate) fn of_value(path: String, value: &'scenario Value) -> Result<Self, ScenarioError> {
        match value.as_table() {
            Some(table) => Ok(Self { path, table }),
            None => Err(ScenarioError::InvalidValue {
                field: path,
                expected: "a table",
            }),
        }
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn field(&self, key: &str) -> String {
        if self.path.is_empty() {
            key.to_owned()
        } else {
            format!("{}.{key}", self.path)
        }
    }

    pub(crate) fn only_entry(&self) -> Option<(&'scenario str, &'scenario Value)> {
        let mut entries = self.table.iter();
        match (entries.next(), entries.next()) {
            (Some((key, value)), None) => Some((key.as_str(), value)),
            _ => None,
        }
    }

    pub(crate) fn refuse_keys_other_than(&self, known: &[&str]) -> Result<(), ScenarioError> {
        match self.table.keys().find(|key| !known.contains(&key.as_str())) {
            Some(unknown) => Err(ScenarioError::UnknownField {
                field: self.field(unknown),
            }),
            None => Ok(()),
        }
    }

    pub(crate) fn flag(&self, key: &str) -> Result<bool, ScenarioError> {
        self.required(key)?
            .as_bool()
            .ok_or_else(|| self.invalid(key, "true or false"))
    }

    pub(crate) fn error_code(&self, key: &str) -> Result<i32, ScenarioError> {
        match self.required(key)?.as_integer().map(i32::try_from) {
            Some(Ok(code)) => Ok(code),
            _ => Err(self.invalid(key, "an integer error code")),
        }
    }

    pub(crate) fn text(&self, key: &str) -> Result<String, ScenarioError> {
        text_of(self.field(key), self.required(key)?)
    }

    pub(crate) fn optional_text(&self, key: &str) -> Result<Option<String>, ScenarioError> {
        self.table
            .get(key)
            .map(|value| text_of(self.field(key), value))
            .transpose()
    }

    pub(crate) fn texts(&self, key: &str) -> Result<Vec<String>, ScenarioError> {
        let Some(value) = self.table.get(key) else {
            return Ok(Vec::new());
        };
        let refusal = || self.invalid(key, "a list of strings");
        value
            .as_array()
            .ok_or_else(refusal)?
            .iter()
            .map(|item| item.as_str().map(str::to_owned).ok_or_else(refusal))
            .collect()
    }

    pub(crate) fn json_object(
        &self,
        key: &str,
    ) -> Result<serde_json::Map<String, serde_json::Value>, ScenarioError> {
        let Some(value) = self.table.get(key) else {
            return Ok(serde_json::Map::new());
        };
        match serde_json::to_value(value) {
            Ok(serde_json::Value::Object(object)) => Ok(object),
            _ => Err(self.invalid(key, "a table")),
        }
    }

    pub(crate) fn tables(&self, key: &str) -> Result<Vec<ScenarioTable<'scenario>>, ScenarioError> {
        let Some(value) = self.table.get(key) else {
            return Ok(Vec::new());
        };
        value
            .as_array()
            .ok_or_else(|| self.invalid(key, "a list of tables"))?
            .iter()
            .enumerate()
            .map(|(index, item)| {
                Self::of_value(format!("{}[{}]", self.field(key), index + 1), item)
            })
            .collect()
    }

    fn required(&self, key: &str) -> Result<&'scenario Value, ScenarioError> {
        self.table
            .get(key)
            .ok_or_else(|| ScenarioError::MissingField {
                field: self.field(key),
            })
    }

    fn invalid(&self, key: &str, expected: &'static str) -> ScenarioError {
        ScenarioError::InvalidValue {
            field: self.field(key),
            expected,
        }
    }
}

pub(crate) fn text_of(field: String, value: &Value) -> Result<String, ScenarioError> {
    match value.as_str() {
        Some(text) => Ok(text.to_owned()),
        None => Err(ScenarioError::InvalidValue {
            field,
            expected: "a string",
        }),
    }
}
