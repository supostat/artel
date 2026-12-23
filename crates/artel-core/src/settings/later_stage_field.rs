use toml::Value;

use super::{FieldForm, FieldPlace, Stage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaterStageField {
    stage: Stage,
    place: FieldPlace,
    name: &'static str,
    form: FieldForm,
}

pub const LATER_STAGE_FIELDS: &[LaterStageField] = &[
    LaterStageField::of_any_value(Stage::OneB, FieldPlace::Step, "spawn"),
    LaterStageField::new(
        Stage::OneV,
        FieldPlace::Step,
        "when",
        FieldForm::CommandList,
    ),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Step, "quick"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Step, "timeout"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "quick"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "quick_timeout"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "protect"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "count"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "timeout"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Gate, "retry_flaky"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Worktree, "snapshot"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Worktree, "restore"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::Worktree, "keep_days"),
    LaterStageField::of_any_value(Stage::OneV, FieldPlace::TopLevel, "safety"),
    LaterStageField::of_any_value(Stage::TwoA, FieldPlace::TopLevel, "memory"),
    LaterStageField::new(
        Stage::TwoA,
        FieldPlace::Step,
        "role",
        FieldForm::RoleWithModelAgent,
    ),
    LaterStageField::of_any_value(Stage::TwoB, FieldPlace::TopLevel, "context"),
    LaterStageField::of_any_value(Stage::Three, FieldPlace::Step, "evidence"),
    LaterStageField::of_any_value(Stage::Three, FieldPlace::Worktree, "run"),
    LaterStageField::of_any_value(Stage::Three, FieldPlace::Worktree, "url"),
    LaterStageField::of_any_value(Stage::Three, FieldPlace::Worktree, "port_env"),
    LaterStageField::new(Stage::Four, FieldPlace::Step, "when", FieldForm::Question),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::Step, "scout"),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::Step, "on_stuck"),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::Step, "on_context"),
    LaterStageField::new(
        Stage::Four,
        FieldPlace::Decisions,
        "mode",
        FieldForm::Text("timeout"),
    ),
    LaterStageField::new(
        Stage::Four,
        FieldPlace::Decisions,
        "mode",
        FieldForm::Text("auto"),
    ),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::Decisions, "timeout"),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::Decisions, "min_confidence"),
    LaterStageField::of_any_value(Stage::Four, FieldPlace::TopLevel, "retro"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::Step, "race"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::Worktree, "warm"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::TopLevel, "limits"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::RegisteredProject, "priority"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::TopLevel, "schedule"),
    LaterStageField::of_any_value(Stage::Five, FieldPlace::TopLevel, "trigger"),
];

impl LaterStageField {
    const fn new(stage: Stage, place: FieldPlace, name: &'static str, form: FieldForm) -> Self {
        Self {
            stage,
            place,
            name,
            form,
        }
    }

    const fn of_any_value(stage: Stage, place: FieldPlace, name: &'static str) -> Self {
        Self::new(stage, place, name, FieldForm::AnyValue)
    }

    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn place(&self) -> FieldPlace {
        self.place
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn form(&self) -> FieldForm {
        self.form
    }

    pub(crate) fn declared_as(
        place: FieldPlace,
        name: &str,
        value: &Value,
    ) -> Option<&'static Self> {
        LATER_STAGE_FIELDS.iter().find(|later_stage_field| {
            later_stage_field.place == place
                && later_stage_field.name == name
                && later_stage_field.form.describes(value)
        })
    }

    pub(crate) fn of_model_agent_on_step_role() -> Option<&'static Self> {
        LATER_STAGE_FIELDS
            .iter()
            .find(|later_stage_field| later_stage_field.form == FieldForm::RoleWithModelAgent)
    }
}
