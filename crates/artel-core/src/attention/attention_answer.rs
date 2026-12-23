#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttentionAnswer {
    Option(String),
    Text(String),
}

impl AttentionAnswer {
    pub fn option(option_id: &str) -> Self {
        Self::Option(option_id.to_owned())
    }
}
