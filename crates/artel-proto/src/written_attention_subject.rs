use serde::{Deserialize, Serialize};

use crate::subject_without_a_task::SubjectWithoutATask;
use crate::{AttentionSubject, TaskAddress};

#[derive(Serialize, Deserialize)]
pub(crate) struct WrittenAttentionSubject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) task: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) subject: Option<SubjectWithoutATask>,
}

impl From<AttentionSubject> for WrittenAttentionSubject {
    fn from(subject: AttentionSubject) -> Self {
        let (project, task, subject) = match subject {
            AttentionSubject::Task(TaskAddress { project, task }) => {
                (Some(project), Some(task), None)
            }
            AttentionSubject::Journal { project } => {
                (Some(project), None, Some(SubjectWithoutATask::Journal))
            }
            AttentionSubject::Settings => (None, None, Some(SubjectWithoutATask::Settings)),
            AttentionSubject::Processes => (None, None, Some(SubjectWithoutATask::Processes)),
        };
        Self {
            project,
            task,
            subject,
        }
    }
}

impl TryFrom<WrittenAttentionSubject> for AttentionSubject {
    type Error = &'static str;

    fn try_from(written: WrittenAttentionSubject) -> Result<Self, Self::Error> {
        let WrittenAttentionSubject {
            project,
            task,
            subject,
        } = written;
        match (project, task, subject) {
            (Some(project), Some(task), None) => Ok(Self::Task(TaskAddress { project, task })),
            (Some(project), None, Some(SubjectWithoutATask::Journal)) => {
                Ok(Self::Journal { project })
            }
            (None, None, Some(SubjectWithoutATask::Settings)) => Ok(Self::Settings),
            (None, None, Some(SubjectWithoutATask::Processes)) => Ok(Self::Processes),
            _ => Err(
                "expected `project` with `task`, `project` with the subject `journal` \
                 or one of the subjects `settings` and `processes` alone",
            ),
        }
    }
}
