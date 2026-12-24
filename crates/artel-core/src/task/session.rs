#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Session {
    pub(super) id: String,
    pub(super) role: String,
    pub(super) agent: Option<String>,
    pub(super) model: Option<String>,
    pub(super) tools_connected: bool,
}
