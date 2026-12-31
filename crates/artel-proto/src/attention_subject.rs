use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::TaskAddress;
use crate::written_attention_subject::WrittenAttentionSubject;

const JOURNAL_AFTER_THE_PROJECT: &str = "/journal";
const SETTINGS: &str = "settings";
const PROCESSES: &str = "processes";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "WrittenAttentionSubject", into = "WrittenAttentionSubject")]
pub enum AttentionSubject {
    Task(TaskAddress),
    Journal { project: String },
    Settings,
    Processes,
}

impl From<&TaskAddress> for AttentionSubject {
    fn from(task: &TaskAddress) -> Self {
        Self::Task(task.clone())
    }
}

impl Display for AttentionSubject {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Task(task) => task.fmt(formatter),
            Self::Journal { project } => write!(formatter, "{project}{JOURNAL_AFTER_THE_PROJECT}"),
            Self::Settings => formatter.write_str(SETTINGS),
            Self::Processes => formatter.write_str(PROCESSES),
        }
    }
}

impl FromStr for AttentionSubject {
    type Err = String;

    fn from_str(written: &str) -> Result<Self, Self::Err> {
        match written {
            SETTINGS => return Ok(Self::Settings),
            PROCESSES => return Ok(Self::Processes),
            _ => {}
        }
        match written.strip_suffix(JOURNAL_AFTER_THE_PROJECT) {
            Some(project) if !project.is_empty() => Ok(Self::Journal {
                project: project.to_owned(),
            }),
            _ => written.parse().map(Self::Task).map_err(|_| {
                format!(
                    "`{written}` is not an address of the attention queue: \
                     expected <project>/<number>, <project>/journal, settings or processes"
                )
            }),
        }
    }
}
