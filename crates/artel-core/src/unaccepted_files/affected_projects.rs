use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AffectedProjects {
    Every,
    Only(BTreeSet<String>),
}

impl AffectedProjects {
    pub fn include(&self, project: &str) -> bool {
        match self {
            Self::Every => true,
            Self::Only(projects) => projects.contains(project),
        }
    }
}
