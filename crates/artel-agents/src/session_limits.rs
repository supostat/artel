use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionLimits {
    pub opening: Duration,
    pub turn: Duration,
    pub silence: Duration,
    pub answer_to_cancel: Duration,
}
