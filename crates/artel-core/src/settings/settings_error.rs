use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use super::{FieldLocation, LaterStageField, Stage};

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("settings path {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{file} is not valid TOML: {source}")]
    Syntax {
        file: PathBuf,
        #[source]
        source: Box<toml::de::Error>,
    },
    #[error("{location} is not known")]
    UnknownField { location: FieldLocation },
    #[error("{location} belongs to stage {stage}, which Artel does not support yet")]
    LaterStageField {
        location: FieldLocation,
        stage: Stage,
    },
    #[error("{location} is required")]
    MissingField { location: FieldLocation },
    #[error("{location} must be {expected}")]
    InvalidValue {
        location: FieldLocation,
        expected: &'static str,
    },
    #[error("{location} does not apply to an agent of kind `{kind}`")]
    FieldOfAnotherAgentKind {
        location: FieldLocation,
        kind: &'static str,
    },
    #[error("{location} names {variable}, which only the harness sets")]
    ReservedEnvironmentVariable {
        location: FieldLocation,
        variable: String,
    },
    #[error(
        "{location} needs `{missing}` in the same section: \
         what one of them saves the other returns"
    )]
    StackStateNeedsBothFields {
        location: FieldLocation,
        missing: &'static str,
    },
    #[error("{location} lists no candidates")]
    RoleWithoutCandidates { location: FieldLocation },
    #[error("{location} names agent `{agent}`, which [agents] does not describe")]
    UnknownAgent {
        location: FieldLocation,
        agent: String,
    },
    #[error("{location} names role `{role}`, which [roles] does not describe")]
    UnknownRole {
        location: FieldLocation,
        role: String,
    },
    #[error("{location} repeats the id `{id}` of an earlier step")]
    RepeatedStepId { location: FieldLocation, id: String },
    #[error("{location} needs `approve` on the same step")]
    ReturnWithoutApproval { location: FieldLocation },
    #[error("{location} names `{step}`, which is not an earlier step")]
    ReturnNotToEarlierStep {
        location: FieldLocation,
        step: String,
    },
    #[error(
        "{location} cannot be given in the plan of a task: \
         the base gate was set when the task was created"
    )]
    BaseGateInAPlan { location: FieldLocation },
    #[error("{location} points to {path}: {source}")]
    UnreadableInstruction {
        location: FieldLocation,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("workflow template name {name:?} is not a single file name")]
    InvalidTemplateName { name: String },
    #[error("workflow template {name:?} is not found in {searched:?}")]
    TemplateNotFound {
        name: String,
        searched: Vec<PathBuf>,
    },
}

impl SettingsError {
    pub(crate) fn io(path: &Path) -> impl FnOnce(io::Error) -> Self {
        move |source| Self::Io {
            path: path.to_owned(),
            source,
        }
    }

    pub(crate) fn of_later_stage(
        location: FieldLocation,
        later_stage_field: &LaterStageField,
    ) -> Self {
        Self::LaterStageField {
            location,
            stage: later_stage_field.stage(),
        }
    }
}
