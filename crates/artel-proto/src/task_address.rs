use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskAddress {
    pub project: String,
    pub task: u64,
}

impl Display for TaskAddress {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.project, self.task)
    }
}

impl FromStr for TaskAddress {
    type Err = String;

    fn from_str(written: &str) -> Result<Self, Self::Err> {
        let not_an_address =
            || format!("`{written}` is not a task address: expected <project>/<number>");
        let (project, task) = written.rsplit_once('/').ok_or_else(not_an_address)?;
        if project.is_empty() {
            return Err(not_an_address());
        }
        Ok(Self {
            project: project.to_owned(),
            task: task.parse().map_err(|_| not_an_address())?,
        })
    }
}
