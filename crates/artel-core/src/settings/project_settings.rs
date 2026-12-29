use std::time::Duration;

use artel_proto::{SyncPolicy, TaskFinish};
use toml::{Table, Value};

use super::gate_settings::GateSettings;
use super::safety_settings::SafetySettings;
use super::worktree_settings::WorktreeSettings;
use super::{
    CopyTerm, DecisionMode, FieldPlace, Roles, SettingsError, SharedSettings, StackStateCommands,
    TableReader,
};
use crate::data_directory::{AcceptedFiles, ProjectDirectory};

const DEFAULT_TURN_TIMEOUT: Duration = Duration::from_secs(60 * 60);
const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const FINISH_WITH_A_BRANCH: &str = "branch";
const SYNC_BY_A_REBASE: &str = "rebase";
const SYNC_BY_A_MERGE: &str = "merge";
const SYNC_BY_THE_ANSWER_OF_THE_HUMAN: &str = "ask";

#[derive(Debug, Clone, PartialEq)]
pub struct ProjectSettings {
    turn_timeout: Duration,
    idle_timeout: Duration,
    worktree: WorktreeSettings,
    gate: GateSettings,
    roles: Roles,
    decision_mode: DecisionMode,
    safety: SafetySettings,
    finish: TaskFinish,
    sync: SyncPolicy,
}

impl ProjectSettings {
    pub fn load(
        project_directory: &ProjectDirectory,
        shared_settings: &SharedSettings,
        accepted_files: &AcceptedFiles,
    ) -> Result<Self, SettingsError> {
        let config_file = project_directory.config_file();
        let config = accepted_files
            .text_of(&config_file)
            .map_err(SettingsError::io(&config_file))?;
        let mut document =
            TableReader::of_optional_text(&config_file, config, Some(FieldPlace::TopLevel))?;
        let turn_timeout = document
            .take_time_limit("turn_timeout")?
            .unwrap_or(DEFAULT_TURN_TIMEOUT);
        let idle_timeout = document
            .take_time_limit("idle_timeout")?
            .unwrap_or(DEFAULT_IDLE_TIMEOUT);
        let finish = read_finish(&mut document)?;
        let sync = read_sync(&mut document)?;
        let worktree =
            WorktreeSettings::read(document.take_section("worktree", Some(FieldPlace::Worktree))?)?;
        let gate = GateSettings::read(document.take_section("gate", Some(FieldPlace::Gate))?)?;
        let roles = shared_settings.roles().clone().with_declared(
            document.take_section("roles", None)?,
            shared_settings.agents_by_name(),
        )?;
        let decision_mode =
            DecisionMode::read(document.take_section("decisions", Some(FieldPlace::Decisions))?)?;
        let safety =
            SafetySettings::read(document.take_section("safety", Some(FieldPlace::Safety))?)?;
        document.finish()?;
        Ok(Self {
            turn_timeout,
            idle_timeout,
            worktree,
            gate,
            roles,
            decision_mode,
            safety,
            finish,
            sync,
        })
    }

    pub fn turn_timeout(&self) -> Duration {
        self.turn_timeout
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    pub fn worktree_section(&self) -> &Table {
        &self.worktree.section_for_the_copies
    }

    pub fn copy_script_timeout(&self) -> Duration {
        self.worktree.script_timeout
    }

    pub fn copy_term(&self) -> Option<CopyTerm> {
        self.worktree.copy_term
    }

    pub fn stack_state_commands(&self) -> Option<&StackStateCommands> {
        self.worktree.stack_state_commands.as_ref()
    }

    pub fn gate_output_tail(&self) -> u32 {
        self.gate.output_tail
    }

    pub fn gate_timeout(&self) -> Duration {
        self.gate.timeout
    }

    pub fn quick_check(&self) -> &[String] {
        &self.gate.quick
    }

    pub fn quick_check_timeout(&self) -> Duration {
        self.gate.quick_timeout
    }

    pub fn protected_paths(&self) -> &[String] {
        &self.gate.protect
    }

    pub fn test_count_command(&self) -> Option<&str> {
        self.gate.count.as_deref()
    }

    pub fn roles(&self) -> &Roles {
        &self.roles
    }

    pub fn decision_mode(&self) -> DecisionMode {
        self.decision_mode
    }

    pub fn environment_variables(&self) -> &[String] {
        &self.safety.environment_variables
    }

    pub fn finish(&self) -> TaskFinish {
        self.finish
    }

    pub fn sync(&self) -> SyncPolicy {
        self.sync
    }
}

fn read_sync(document: &mut TableReader<'_>) -> Result<SyncPolicy, SettingsError> {
    match document.take_text("sync")?.as_deref() {
        None | Some(SYNC_BY_A_REBASE) => Ok(SyncPolicy::Rebase),
        Some(SYNC_BY_A_MERGE) => Ok(SyncPolicy::Merge),
        Some(SYNC_BY_THE_ANSWER_OF_THE_HUMAN) => Ok(SyncPolicy::Ask),
        Some(_) => Err(document.invalid("sync", "\"rebase\", \"merge\" or \"ask\"")),
    }
}

fn read_finish(document: &mut TableReader<'_>) -> Result<TaskFinish, SettingsError> {
    match document.take_text("finish")? {
        Some(finish) if finish != FINISH_WITH_A_BRANCH => Err(document
            .later_stage_refusal("finish", &Value::String(finish))
            .unwrap_or_else(|| document.invalid("finish", "\"branch\""))),
        _ => Ok(TaskFinish::Branch),
    }
}
