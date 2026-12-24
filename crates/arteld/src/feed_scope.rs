#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedScope {
    EveryProject,
    OnlyProject(String),
}

impl FeedScope {
    pub fn of(only_project: Option<String>) -> Self {
        match only_project {
            Some(project) => Self::OnlyProject(project),
            None => Self::EveryProject,
        }
    }

    pub fn covers(&self, project: &str) -> bool {
        match self {
            Self::EveryProject => true,
            Self::OnlyProject(only_project) => only_project == project,
        }
    }
}
