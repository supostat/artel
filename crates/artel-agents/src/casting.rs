use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Casting {
    pub agent_of_the_step: Option<String>,
    pub refused_agents: Vec<String>,
    pub agents_of_roles: BTreeMap<String, String>,
}
