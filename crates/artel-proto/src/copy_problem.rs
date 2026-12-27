use serde::{Deserialize, Serialize};

use crate::CheckedCopy;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CopyProblem {
    NotCreated {
        copy: CheckedCopy,
        failure: String,
    },
    SetupFailed {
        copy: CheckedCopy,
        command: String,
    },
    SetupNotRepeatable {
        command: String,
    },
    TeardownFailed {
        copy: CheckedCopy,
        command: String,
    },
    NotRemoved {
        copy: CheckedCopy,
        directory: String,
        failure: String,
    },
}
