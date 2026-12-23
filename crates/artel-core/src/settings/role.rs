use super::AgentDescription;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Role {
    name: String,
    candidates: Vec<AgentDescription>,
    not_same_as: Option<String>,
}

impl Role {
    pub(super) fn new(
        name: String,
        candidates: Vec<AgentDescription>,
        not_same_as: Option<String>,
    ) -> Self {
        Self {
            name,
            candidates,
            not_same_as,
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn candidates(&self) -> &[AgentDescription] {
        &self.candidates
    }

    pub fn not_same_as(&self) -> Option<&str> {
        self.not_same_as.as_deref()
    }
}
