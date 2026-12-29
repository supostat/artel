use serde::{Deserialize, Serialize};

use crate::subject_without_a_task::SubjectWithoutATask;
use crate::written_attention_subject::WrittenAttentionSubject;
use crate::{AttentionSubject, ChosenAnswer};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "AttentionAnswerParams", into = "AttentionAnswerParams")]
pub struct AttentionAnswer {
    pub subject: AttentionSubject,
    pub attention: u64,
    pub answer: ChosenAnswer,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AttentionAnswerParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    subject: Option<SubjectWithoutATask>,
    attention: u64,
    answer: ChosenAnswer,
}

impl From<AttentionAnswer> for AttentionAnswerParams {
    fn from(attention_answer: AttentionAnswer) -> Self {
        let WrittenAttentionSubject {
            project,
            task,
            subject,
        } = attention_answer.subject.into();
        Self {
            project,
            task,
            subject,
            attention: attention_answer.attention,
            answer: attention_answer.answer,
        }
    }
}

impl TryFrom<AttentionAnswerParams> for AttentionAnswer {
    type Error = &'static str;

    fn try_from(params: AttentionAnswerParams) -> Result<Self, Self::Error> {
        let AttentionAnswerParams {
            project,
            task,
            subject,
            attention,
            answer,
        } = params;
        Ok(Self {
            subject: AttentionSubject::try_from(WrittenAttentionSubject {
                project,
                task,
                subject,
            })?,
            attention,
            answer,
        })
    }
}
