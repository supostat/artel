#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadySignal {
    FromAgent { turn: u64 },
    FromHuman,
}
