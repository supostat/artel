#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionOpening {
    pub role: String,
    pub agent_of_the_step: Option<String>,
    pub refused_agents: Vec<String>,
}
