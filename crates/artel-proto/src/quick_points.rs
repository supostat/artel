use serde::{Deserialize, Serialize};

use crate::{CommandsPoint, EnvironmentPoint, FilesOutsideGitPoint, InstructionsPoint, PointState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuickPoints {
    pub commit: String,
    pub uncommitted_files: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open_tasks: Vec<u64>,
    pub commands: CommandsPoint,
    pub files_outside_git: FilesOutsideGitPoint,
    pub instructions: InstructionsPoint,
    #[serde(default = "EnvironmentPoint::of_a_report_without_the_point")]
    pub environment: EnvironmentPoint,
}

impl QuickPoints {
    pub fn have_a_problem(&self) -> bool {
        [
            self.commands.state,
            self.files_outside_git.state,
            self.instructions.state,
            self.environment.state,
        ]
        .contains(&PointState::Problem)
    }
}
