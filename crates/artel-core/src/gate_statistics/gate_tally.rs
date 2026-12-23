#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GateTally {
    pub visits: u64,
    pub passed_first_attempt: u64,
    pub attempts: u64,
    pub turns: u64,
    pub ceiling_stops: u64,
}
