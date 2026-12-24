use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedGateTally {
    pub agent: String,
    pub role: String,
    pub visits: u64,
    pub passed_first_attempt: u64,
    pub attempts: u64,
    pub turns: u64,
    pub ceiling_stops: u64,
}
