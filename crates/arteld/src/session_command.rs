pub enum SessionCommand {
    Prompt { turn: u64, text: String },
    Cancel,
    DecidePermission { request: String, option: String },
}
