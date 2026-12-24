use artel_agents::SessionLimits;

pub enum SessionCommand {
    Prompt {
        turn: u64,
        text: String,
        limits: SessionLimits,
    },
    Cancel,
    DecidePermission {
        request: String,
        option: String,
    },
}
