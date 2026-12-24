#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Session {
    pub(super) id: String,
    pub(super) role: String,
    pub(super) agent: Option<String>,
    pub(super) model: Option<String>,
    pub(super) tools_connected: bool,
    pub(super) stands_in_for_a_refused_agent: bool,
    pub(super) awaits_a_new_choice_of_the_agent: bool,
}
