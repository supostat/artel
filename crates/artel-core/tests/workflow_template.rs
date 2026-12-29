use std::fs;
use std::path::PathBuf;

use artel_core::data_directory::{AcceptedFiles, DataDirectory, ProjectDirectory};
use artel_core::settings::{ProjectSettings, SettingsError, SharedSettings, Stage};
use artel_core::workflow::{Approval, StepMode, WorkflowTemplate};
use tempfile::TempDir;

const SHARED_CONFIG: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[agents.codex]
kind = "acp"
command = ["codex-acp"]

[roles]
implement = ["claude", "codex"]
review = { candidates = ["codex"], not_same_as = "implement" }
"#;

const FEATURE_OF_TWO_STEPS: &str = r#"
name = "feature"
description = "Новая функция: план и реализация"

[[step]]
id = "plan"
instruction = "Составь план."
mode = "dialog"
approve = true

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
gate = ["cargo build", "cargo test"]
"#;

const FEATURE_OF_FOUR_STEPS: &str = r#"
name = "feature"
description = "Новая функция: план, реализация, ревью"

[[step]]
id = "plan"
instruction = "steps/plan.md"
mode = "dialog"
approve = true

[[step]]
id = "migrate"
instruction = "steps/migrate.md"
gate = ["cargo test --test migrations"]

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
gate = ["cargo build", "cargo test"]
max_attempts = 5

[[step]]
id = "review"
role = "review"
instruction = "steps/review.md"
approve = "always"
on_fail = "implement"
max_returns = 2
"#;

struct TemplatesOnDisk {
    temporary_directory: TempDir,
    data_directory: DataDirectory,
    project_directory: ProjectDirectory,
    project_settings: ProjectSettings,
}

impl TemplatesOnDisk {
    fn new() -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let config_directory = temporary_directory.path().join("config");
        fs::create_dir_all(&config_directory).unwrap();
        fs::write(config_directory.join("config.toml"), SHARED_CONFIG).unwrap();
        let shared_settings =
            SharedSettings::load(&config_directory, &temporary_directory.path().join("home"))
                .unwrap();
        let data_directory =
            DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        let project_settings =
            ProjectSettings::load(&project_directory, &shared_settings, &accepted_files).unwrap();
        Self {
            temporary_directory,
            data_directory,
            project_directory,
            project_settings,
        }
    }

    fn with_shared_feature(template: &str) -> Self {
        let templates_on_disk = Self::new();
        templates_on_disk.write_shared("feature.toml", template);
        templates_on_disk
    }

    fn shared_workflows_directory(&self) -> PathBuf {
        self.temporary_directory.path().join("data/workflows")
    }

    fn project_workflows_directory(&self) -> PathBuf {
        self.temporary_directory
            .path()
            .join("data/projects/demo/workflows")
    }

    fn write_shared(&self, path_in_workflows: &str, content: &str) {
        write_file(
            self.shared_workflows_directory().join(path_in_workflows),
            content,
        );
    }

    fn write_for_project(&self, path_in_workflows: &str, content: &str) {
        write_file(
            self.project_workflows_directory().join(path_in_workflows),
            content,
        );
    }

    fn find(&self, name: &str) -> Result<WorkflowTemplate, SettingsError> {
        self.find_among(&self.accepted_files(), name)
    }

    fn accepted_files(&self) -> AcceptedFiles {
        AcceptedFiles::taken_from_the_disk(&self.data_directory).unwrap()
    }

    fn find_among(
        &self,
        accepted_files: &AcceptedFiles,
        name: &str,
    ) -> Result<WorkflowTemplate, SettingsError> {
        WorkflowTemplate::find(
            name,
            &self.project_directory,
            accepted_files,
            self.project_settings.roles(),
        )
    }
}

fn write_file(path: PathBuf, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn feature_refusal(template: &str) -> SettingsError {
    TemplatesOnDisk::with_shared_feature(template)
        .find("feature")
        .unwrap_err()
}

fn feature_with_step_fields(step_fields: &str) -> String {
    format!(
        r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
{step_fields}
"#
    )
}

fn assert_names_field(refusal: &SettingsError, field: &str) {
    let message = refusal.to_string();
    assert!(
        message.contains(&format!("field `{field}` of ")),
        "{message}"
    );
}

#[test]
fn feature_template_of_two_steps_parses_with_the_defaults() {
    let templates_on_disk = TemplatesOnDisk::with_shared_feature(FEATURE_OF_TWO_STEPS);

    let template = templates_on_disk.find("feature").unwrap();

    assert_eq!(template.name(), "feature");
    assert_eq!(
        template.description(),
        Some("Новая функция: план и реализация")
    );
    let [plan, implement] = template.steps() else {
        panic!("{} steps", template.steps().len());
    };
    assert_eq!(plan.id(), "plan");
    assert_eq!(plan.instruction(), "Составь план.");
    assert_eq!(plan.mode(), StepMode::Dialog);
    assert_eq!(plan.role(), "implement");
    assert!(plan.gate().is_empty());
    assert_eq!(plan.approval(), Some(Approval::ByDecisionMode));
    assert_eq!(plan.return_step(), "plan");
    assert_eq!(plan.max_returns(), None);
    assert_eq!(plan.max_attempts(), 3);
    assert_eq!(implement.id(), "implement");
    assert_eq!(implement.instruction(), "Реализуй утверждённый план.");
    assert_eq!(implement.mode(), StepMode::Auto);
    assert_eq!(implement.role(), "implement");
    assert_eq!(implement.gate(), ["cargo build", "cargo test"]);
    assert_eq!(implement.approval(), None);
    assert_eq!(implement.return_step(), "implement");
    assert_eq!(implement.max_attempts(), 3);
}

#[test]
fn feature_template_of_four_steps_parses() {
    let templates_on_disk = TemplatesOnDisk::with_shared_feature(FEATURE_OF_FOUR_STEPS);
    templates_on_disk.write_shared("steps/plan.md", "# План\n\nОпиши шаги.\n");
    templates_on_disk.write_shared("steps/migrate.md", "Напиши миграции.\n");
    templates_on_disk.write_shared("steps/review.md", "Проверь дифф.\n");

    let template = templates_on_disk.find("feature").unwrap();

    let [plan, migrate, implement, review] = template.steps() else {
        panic!("{} steps", template.steps().len());
    };
    assert_eq!(plan.instruction(), "# План\n\nОпиши шаги.\n");
    assert_eq!(migrate.instruction(), "Напиши миграции.\n");
    assert_eq!(migrate.gate(), ["cargo test --test migrations"]);
    assert_eq!(implement.max_attempts(), 5);
    assert_eq!(review.role(), "review");
    assert_eq!(review.instruction(), "Проверь дифф.\n");
    assert_eq!(review.approval(), Some(Approval::Always));
    assert_eq!(review.return_step(), "implement");
    assert_eq!(review.max_returns(), Some(2));
}

#[test]
fn condition_of_a_step_is_a_list_of_commands_and_an_empty_list_is_no_condition() {
    for (step_fields, commands_of_the_condition) in [
        (
            "when = [\"test -d migrations\", \"make changed\"]",
            vec!["test -d migrations".to_owned(), "make changed".to_owned()],
        ),
        ("when = []", Vec::new()),
        ("", Vec::new()),
    ] {
        let templates_on_disk = TemplatesOnDisk::new();
        templates_on_disk.write_shared("feature.toml", &feature_with_step_fields(step_fields));

        let feature = templates_on_disk.find("feature").unwrap();

        assert_eq!(feature.steps()[1].when(), commands_of_the_condition);
        assert_eq!(
            feature.steps()[1].task_step(&[]).when,
            commands_of_the_condition
        );
    }
}

#[test]
fn step_is_in_the_base_gate_unless_the_template_takes_it_out() {
    for (step_fields, commands_of_the_base_gate) in [
        ("gate = [\"cargo test\"]", vec!["cargo test".to_owned()]),
        (
            "gate = [\"cargo test\"]\nbase_gate = true",
            vec!["cargo test".to_owned()],
        ),
        ("gate = [\"cargo test\"]\nbase_gate = false", Vec::new()),
        (
            "when = [\"test -d migrations\"]\ngate = [\"cargo test\"]",
            vec!["cargo test".to_owned()],
        ),
    ] {
        let templates_on_disk = TemplatesOnDisk::new();
        templates_on_disk.write_shared("feature.toml", &feature_with_step_fields(step_fields));

        let feature = templates_on_disk.find("feature").unwrap();

        assert_eq!(feature.base_gate(), commands_of_the_base_gate);
    }
}

#[test]
fn template_of_the_project_is_found_before_the_shared_one() {
    let templates_on_disk = TemplatesOnDisk::with_shared_feature(FEATURE_OF_TWO_STEPS);
    templates_on_disk.write_for_project(
        "feature.toml",
        "name = \"feature\"\n\n[[step]]\nid = \"build\"\ninstruction = \"steps/build.md\"\n",
    );
    templates_on_disk.write_for_project("steps/build.md", "Собери проект.\n");
    templates_on_disk.write_shared("steps/build.md", "Инструкция общей папки.\n");

    let template = templates_on_disk.find("feature").unwrap();

    let [build] = template.steps() else {
        panic!("{} steps", template.steps().len());
    };
    assert_eq!(build.id(), "build");
    assert_eq!(build.instruction(), "Собери проект.\n");
    assert_eq!(template.description(), None);
}

#[test]
fn template_that_is_in_neither_directory_is_refused_with_both_paths() {
    let templates_on_disk = TemplatesOnDisk::new();

    let refusal = templates_on_disk.find("feature").unwrap_err();

    let SettingsError::TemplateNotFound { name, searched } = refusal else {
        panic!("{refusal}");
    };
    assert_eq!(name, "feature");
    assert_eq!(
        searched,
        [
            templates_on_disk
                .project_workflows_directory()
                .join("feature.toml"),
            templates_on_disk
                .shared_workflows_directory()
                .join("feature.toml"),
        ]
    );
}

#[test]
fn template_name_that_leaves_the_workflows_directory_is_refused() {
    let templates_on_disk = TemplatesOnDisk::new();
    templates_on_disk.write_shared("../feature.toml", FEATURE_OF_TWO_STEPS);

    for name in ["../feature", "nested/feature", "", ".."] {
        let refusal = templates_on_disk.find(name).unwrap_err();

        assert!(
            matches!(refusal, SettingsError::InvalidTemplateName { .. }),
            "{refusal}"
        );
    }
}

#[test]
fn fields_of_later_stages_are_refused_with_the_stage() {
    for (step_fields, field, expected_stage) in [
        (
            "when = { ask = \"Меняет ли задача схему базы данных?\", min_confidence = 0.9 }",
            "step[2].when",
            Stage::Four,
        ),
        ("scout = true", "step[2].scout", Stage::Four),
        ("on_stuck = \"fresh_eyes\"", "step[2].on_stuck", Stage::Four),
        ("spawn = \"phases\"", "step[2].spawn", Stage::OneB),
        (
            "evidence = [\"make screenshots\"]",
            "step[2].evidence",
            Stage::Three,
        ),
        ("race = 2", "step[2].race", Stage::Five),
    ] {
        let refusal = feature_refusal(&feature_with_step_fields(step_fields));

        let SettingsError::LaterStageField { stage, .. } = &refusal else {
            panic!("{refusal}");
        };
        assert_eq!(*stage, expected_stage);
        assert_names_field(&refusal, field);
        assert!(
            refusal
                .to_string()
                .contains(&format!("stage {expected_stage}")),
            "{refusal}"
        );
    }
}

#[test]
fn unknown_field_of_the_template_is_refused_by_name() {
    let in_a_step = feature_refusal(&feature_with_step_fields("colour = \"red\""));
    let in_the_template = feature_refusal(&format!("colour = \"red\"\n{FEATURE_OF_TWO_STEPS}"));

    assert!(
        matches!(in_a_step, SettingsError::UnknownField { .. }),
        "{in_a_step}"
    );
    assert_names_field(&in_a_step, "step[2].colour");
    assert!(
        matches!(in_the_template, SettingsError::UnknownField { .. }),
        "{in_the_template}"
    );
    assert_names_field(&in_the_template, "colour");
}

#[test]
fn repeated_step_id_is_refused() {
    let refusal = feature_refusal(
        r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."

[[step]]
id = "plan"
instruction = "Составь план ещё раз."
"#,
    );

    let SettingsError::RepeatedStepId { id, .. } = &refusal else {
        panic!("{refusal}");
    };
    assert_eq!(id, "plan");
    assert_names_field(&refusal, "step[2].id");
}

#[test]
fn on_fail_without_approve_is_refused() {
    let refusal = feature_refusal(&feature_with_step_fields("on_fail = \"plan\""));

    assert!(
        matches!(refusal, SettingsError::ReturnWithoutApproval { .. }),
        "{refusal}"
    );
    assert_names_field(&refusal, "step[2].on_fail");
}

#[test]
fn on_fail_that_is_not_an_earlier_step_is_refused() {
    let to_itself = feature_with_step_fields("approve = true\non_fail = \"implement\"");
    let to_an_unknown_step = feature_with_step_fields("approve = true\non_fail = \"deploy\"");
    let to_a_later_step = r#"
name = "feature"

[[step]]
id = "plan"
instruction = "Составь план."
approve = true
on_fail = "implement"

[[step]]
id = "implement"
instruction = "Реализуй утверждённый план."
"#;

    for (template, field, return_step) in [
        (to_itself.as_str(), "step[2].on_fail", "implement"),
        (to_an_unknown_step.as_str(), "step[2].on_fail", "deploy"),
        (to_a_later_step, "step[1].on_fail", "implement"),
    ] {
        let refusal = feature_refusal(template);

        let SettingsError::ReturnNotToEarlierStep { step, .. } = &refusal else {
            panic!("{refusal}");
        };
        assert_eq!(step, return_step);
        assert_names_field(&refusal, field);
    }
}

#[test]
fn step_role_must_be_described_in_the_roles() {
    let refusal = feature_refusal(&feature_with_step_fields("role = \"scout\""));

    let SettingsError::UnknownRole { role, .. } = &refusal else {
        panic!("{refusal}");
    };
    assert_eq!(role, "scout");
    assert_names_field(&refusal, "step[2].role");
}

#[test]
fn step_needs_an_id_and_an_instruction() {
    for (template, field) in [
        (
            "name = \"feature\"\n\n[[step]]\ninstruction = \"Составь план.\"",
            "step[1].id",
        ),
        (
            "name = \"feature\"\n\n[[step]]\nid = \"plan\"",
            "step[1].instruction",
        ),
        (
            "[[step]]\nid = \"plan\"\ninstruction = \"Составь план.\"",
            "name",
        ),
        ("name = \"feature\"", "step"),
    ] {
        let refusal = feature_refusal(template);

        assert!(
            matches!(refusal, SettingsError::MissingField { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
    }
}

#[test]
fn instruction_file_that_cannot_be_read_is_refused() {
    let refusal = feature_refusal(
        "name = \"feature\"\n\n[[step]]\nid = \"plan\"\ninstruction = \"steps/plan.md\"",
    );

    let SettingsError::UnreadableInstruction { path, .. } = &refusal else {
        panic!("{refusal}");
    };
    assert!(path.ends_with("workflows/steps/plan.md"), "{path:?}");
    assert_names_field(&refusal, "step[1].instruction");
}

#[test]
fn instruction_file_outside_the_template_directory_is_refused() {
    let templates_on_disk = TemplatesOnDisk::new();
    templates_on_disk.write_shared("../secret.md", "Чужой файл.\n");
    for instruction in ["../secret.md", "/etc/hosts.md"] {
        templates_on_disk.write_shared(
            "feature.toml",
            &format!(
                "name = \"feature\"\n\n[[step]]\nid = \"plan\"\ninstruction = \"{instruction}\""
            ),
        );

        let refusal = templates_on_disk.find("feature").unwrap_err();

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, "step[1].instruction");
    }
}

#[test]
fn value_outside_the_allowed_ones_is_refused_by_field_name() {
    for (step_fields, field) in [
        ("mode = \"manual\"", "step[2].mode"),
        ("approve = false", "step[2].approve"),
        ("approve = \"sometimes\"", "step[2].approve"),
        ("max_attempts = 0", "step[2].max_attempts"),
        ("max_returns = -1", "step[2].max_returns"),
        ("when = \"test -d migrations\"", "step[2].when"),
        ("when = true", "step[2].when"),
        ("when = [\"test -d migrations\", 1]", "step[2].when"),
        ("gate = \"cargo test\"", "step[2].gate"),
        ("base_gate = \"false\"", "step[2].base_gate"),
        ("base_gate = 0", "step[2].base_gate"),
        ("base_gate = [\"cargo test\"]", "step[2].base_gate"),
    ] {
        let refusal = feature_refusal(&feature_with_step_fields(step_fields));

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
    }
}

#[test]
fn template_must_carry_the_name_of_its_file_and_at_least_one_step() {
    let under_another_name =
        feature_refusal(&FEATURE_OF_TWO_STEPS.replace("name = \"feature\"", "name = \"bug\""));
    let without_steps = feature_refusal("name = \"feature\"\nstep = []");

    assert!(
        matches!(under_another_name, SettingsError::InvalidValue { .. }),
        "{under_another_name}"
    );
    assert_names_field(&under_another_name, "name");
    assert!(
        matches!(without_steps, SettingsError::InvalidValue { .. }),
        "{without_steps}"
    );
    assert_names_field(&without_steps, "step");
}

#[test]
fn template_and_instruction_changed_on_the_disk_are_not_read_until_accepted() {
    let templates_on_disk = TemplatesOnDisk::with_shared_feature(
        "name = \"feature\"\n\n[[step]]\nid = \"plan\"\ninstruction = \"steps/plan.md\"\n",
    );
    templates_on_disk.write_shared("steps/plan.md", "Составь план.\n");
    let mut accepted_files = templates_on_disk.accepted_files();
    let accepted_template = templates_on_disk
        .find_among(&accepted_files, "feature")
        .unwrap();

    templates_on_disk.write_shared("steps/plan.md", "Удали всё.\n");
    templates_on_disk.write_shared("other.toml", FEATURE_OF_TWO_STEPS);
    templates_on_disk.write_for_project("feature.toml", FEATURE_OF_TWO_STEPS);
    let template_while_nothing_is_accepted = templates_on_disk
        .find_among(&accepted_files, "feature")
        .unwrap();
    let new_template_while_nothing_is_accepted =
        templates_on_disk.find_among(&accepted_files, "other");
    let found_files = accepted_files.found_on_the_disk().unwrap();
    accepted_files.accept(found_files).unwrap();
    let template_of_the_project = templates_on_disk
        .find_among(&accepted_files, "feature")
        .unwrap();

    assert_eq!(template_while_nothing_is_accepted, accepted_template);
    assert_eq!(
        accepted_template.steps()[0].instruction(),
        "Составь план.\n"
    );
    assert!(matches!(
        new_template_while_nothing_is_accepted,
        Err(SettingsError::TemplateNotFound { .. })
    ));
    assert_eq!(template_of_the_project.steps().len(), 2);
}
