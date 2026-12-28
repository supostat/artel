use toml::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldForm {
    AnyValue,
    Question,
    Text(&'static str),
    RoleWithModelAgent,
}

impl FieldForm {
    pub(super) fn describes(self, value: &Value) -> bool {
        match self {
            Self::AnyValue => true,
            Self::Question => value.is_table(),
            Self::Text(text) => value.as_str() == Some(text),
            Self::RoleWithModelAgent => false,
        }
    }
}
