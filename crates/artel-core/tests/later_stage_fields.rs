use std::fs;
use std::path::{Path, PathBuf};

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{
    FieldForm, FieldPlace, LATER_STAGE_FIELDS, LaterStageField, ProjectSettings, SettingsError,
    SharedSettings, Stage,
};
use artel_core::workflow::WorkflowTemplate;
use artel_proto::{SyncPolicy, TaskFinish};
use tempfile::TempDir;

const SHARED_CONFIG: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[agents.local-small]
kind = "model"
endpoint = "http://localhost:11434"

[roles]
implement = ["claude"]
role-with-a-model-agent = ["claude", "local-small"]
"#;

struct SettingsOnDisk {
    temporary_directory: TempDir,
}

impl SettingsOnDisk {
    fn new() -> Self {
        let settings_on_disk = Self {
            temporary_directory: tempfile::tempdir().unwrap(),
        };
        settings_on_disk.write("config/config.toml", SHARED_CONFIG);
        settings_on_disk
    }

    fn write(&self, path_in_temporary_directory: &str, content: &str) {
        let path = self.path(path_in_temporary_directory);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn path(&self, path_in_temporary_directory: &str) -> PathBuf {
        self.temporary_directory
            .path()
            .join(path_in_temporary_directory)
    }

    fn load_shared(&self) -> Result<SharedSettings, SettingsError> {
        SharedSettings::load(&self.path("config"), &self.path("home"))
    }

    fn load_project(&self) -> Result<ProjectSettings, SettingsError> {
        let data_directory = DataDirectory::initialize(self.path("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        ProjectSettings::load(&project_directory, &self.load_shared()?, &accepted_files)
    }

    fn find_feature_template(&self) -> Result<WorkflowTemplate, SettingsError> {
        let data_directory = DataDirectory::initialize(self.path("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        let project_settings =
            ProjectSettings::load(&project_directory, &self.load_shared()?, &accepted_files)?;
        WorkflowTemplate::find(
            "feature",
            &project_directory,
            &accepted_files,
            project_settings.roles(),
        )
    }
}

struct DeclaredLaterStageField {
    field: String,
    file: PathBuf,
    refusal: SettingsError,
}

fn declare(later_stage_field: &LaterStageField) -> DeclaredLaterStageField {
    let settings_on_disk = SettingsOnDisk::new();
    let name = later_stage_field.name();
    let value = value_of(later_stage_field.form());
    match later_stage_field.place() {
        FieldPlace::TopLevel => declare_in_project_config(
            &settings_on_disk,
            &top_level_declaration(later_stage_field),
            name.to_owned(),
        ),
        FieldPlace::Gate => declare_in_project_config(
            &settings_on_disk,
            &format!("[gate]\n{name} = {value}"),
            format!("gate.{name}"),
        ),
        FieldPlace::Worktree => declare_in_project_config(
            &settings_on_disk,
            &format!("[worktree]\n{name} = {value}"),
            format!("worktree.{name}"),
        ),
        FieldPlace::Decisions => declare_in_project_config(
            &settings_on_disk,
            &format!("[decisions]\n{name} = {value}"),
            format!("decisions.{name}"),
        ),
        FieldPlace::Safety => declare_in_project_config(
            &settings_on_disk,
            &format!("[safety]\n{name} = {value}"),
            format!("safety.{name}"),
        ),
        FieldPlace::RegisteredProject => declare_in_shared_config(
            &settings_on_disk,
            &format!("{SHARED_CONFIG}\n[projects.demo]\npath = \"/work/demo\"\n{name} = {value}"),
            format!("projects.demo.{name}"),
        ),
        FieldPlace::Step => {
            settings_on_disk.write(
                "data/workflows/feature.toml",
                &format!(
                    "name = \"feature\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Реализуй.\"\n{name} = {value}"
                ),
            );
            DeclaredLaterStageField {
                field: format!("step[1].{name}"),
                file: settings_on_disk.path("data/workflows/feature.toml"),
                refusal: settings_on_disk.find_feature_template().unwrap_err(),
            }
        }
    }
}

fn declare_in_project_config(
    settings_on_disk: &SettingsOnDisk,
    project_config: &str,
    field: String,
) -> DeclaredLaterStageField {
    settings_on_disk.write("data/projects/demo/config.toml", project_config);
    DeclaredLaterStageField {
        field,
        file: settings_on_disk.path("data/projects/demo/config.toml"),
        refusal: settings_on_disk.load_project().unwrap_err(),
    }
}

fn declare_in_shared_config(
    settings_on_disk: &SettingsOnDisk,
    shared_config: &str,
    field: String,
) -> DeclaredLaterStageField {
    settings_on_disk.write("config/config.toml", shared_config);
    DeclaredLaterStageField {
        field,
        file: settings_on_disk.path("config/config.toml"),
        refusal: settings_on_disk.load_shared().unwrap_err(),
    }
}

fn top_level_declaration(later_stage_field: &LaterStageField) -> String {
    let name = later_stage_field.name();
    match later_stage_field.form() {
        FieldForm::Text(text) => format!("{name} = \"{text}\"\n"),
        _ => format!("[{name}]\n"),
    }
}

fn value_of(form: FieldForm) -> String {
    match form {
        FieldForm::AnyValue => "true".to_owned(),
        FieldForm::Question => "{ ask = \"Меняет ли задача схему базы данных?\" }".to_owned(),
        FieldForm::Text(text) => format!("\"{text}\""),
        FieldForm::RoleWithModelAgent => "\"role-with-a-model-agent\"".to_owned(),
    }
}

fn assert_refused_as(
    later_stage_field: &LaterStageField,
    refusal: &SettingsError,
    field: &str,
    file: &Path,
) {
    let SettingsError::LaterStageField { location, stage } = refusal else {
        panic!("{later_stage_field:?}: {refusal}");
    };
    assert_eq!(*stage, later_stage_field.stage(), "{later_stage_field:?}");
    assert_eq!(location.field(), field, "{later_stage_field:?}");
    assert_eq!(location.file(), file, "{later_stage_field:?}");
    let message = refusal.to_string();
    assert!(message.contains(&format!("field `{field}`")), "{message}");
    assert!(
        message.contains(&format!("stage {},", later_stage_field.stage())),
        "{message}"
    );
}

#[test]
fn every_row_of_the_table_is_refused_with_its_field_and_its_stage() {
    assert!(!LATER_STAGE_FIELDS.is_empty());
    for later_stage_field in LATER_STAGE_FIELDS {
        let declared = declare(later_stage_field);

        assert_refused_as(
            later_stage_field,
            &declared.refusal,
            &declared.field,
            &declared.file,
        );
    }
}

#[test]
fn only_a_question_in_the_condition_of_a_step_belongs_to_a_later_stage() {
    let forms_of_the_condition: Vec<(FieldForm, Stage)> = LATER_STAGE_FIELDS
        .iter()
        .filter(|later_stage_field| later_stage_field.name() == "when")
        .map(|later_stage_field| (later_stage_field.form(), later_stage_field.stage()))
        .collect();

    assert_eq!(forms_of_the_condition, [(FieldForm::Question, Stage::Four)]);
}

#[test]
fn repeat_of_a_red_gate_is_the_only_field_left_for_the_stage_of_the_core() {
    let fields_of_the_stage: Vec<(FieldPlace, &str)> = LATER_STAGE_FIELDS
        .iter()
        .filter(|later_stage_field| later_stage_field.stage() == Stage::OneV)
        .map(|later_stage_field| (later_stage_field.place(), later_stage_field.name()))
        .collect();

    assert_eq!(fields_of_the_stage, [(FieldPlace::Gate, "retry_flaky")]);
}

#[test]
fn secret_and_net_allow_of_the_safety_section_belong_to_the_fifth_stage() {
    let fields_of_the_section: Vec<(&str, Stage)> = LATER_STAGE_FIELDS
        .iter()
        .filter(|later_stage_field| later_stage_field.place() == FieldPlace::Safety)
        .map(|later_stage_field| (later_stage_field.name(), later_stage_field.stage()))
        .collect();

    assert_eq!(
        fields_of_the_section,
        [("secret", Stage::Five), ("net_allow", Stage::Five)]
    );
}

#[test]
fn top_level_field_of_a_later_stage_is_refused_in_the_shared_config_too() {
    let top_level_fields = LATER_STAGE_FIELDS
        .iter()
        .filter(|later_stage_field| later_stage_field.place() == FieldPlace::TopLevel);
    for later_stage_field in top_level_fields {
        let declared = declare_in_shared_config(
            &SettingsOnDisk::new(),
            &format!(
                "{}{SHARED_CONFIG}",
                top_level_declaration(later_stage_field)
            ),
            later_stage_field.name().to_owned(),
        );

        assert_refused_as(
            later_stage_field,
            &declared.refusal,
            &declared.field,
            &declared.file,
        );
    }
}

#[test]
fn task_finishes_with_a_branch_whether_the_project_says_so_or_not() {
    for project_config in ["", "finish = \"branch\""] {
        let settings_on_disk = SettingsOnDisk::new();
        settings_on_disk.write("data/projects/demo/config.toml", project_config);

        assert_eq!(
            settings_on_disk.load_project().unwrap().finish(),
            TaskFinish::Branch
        );
    }
}

#[test]
fn finish_that_no_stage_knows_is_refused_with_the_accepted_value() {
    let declared = declare_in_project_config(
        &SettingsOnDisk::new(),
        "finish = \"rebase\"",
        "finish".to_owned(),
    );

    let SettingsError::InvalidValue { location, expected } = &declared.refusal else {
        panic!("{}", declared.refusal);
    };
    assert_eq!(location.field(), declared.field);
    assert_eq!(location.file(), declared.file);
    assert_eq!(*expected, "\"branch\"");
}

#[test]
fn finish_belongs_to_the_config_of_a_project() {
    let declared = declare_in_shared_config(
        &SettingsOnDisk::new(),
        &format!("finish = \"branch\"\n{SHARED_CONFIG}"),
        "finish".to_owned(),
    );

    assert!(
        matches!(declared.refusal, SettingsError::UnknownField { .. }),
        "{}",
        declared.refusal
    );
}

#[test]
fn branch_is_synchronized_by_a_rebase_unless_the_project_says_otherwise() {
    for (project_config, policy) in [
        ("", SyncPolicy::Rebase),
        ("sync = \"rebase\"", SyncPolicy::Rebase),
        ("sync = \"merge\"", SyncPolicy::Merge),
        ("sync = \"ask\"", SyncPolicy::Ask),
    ] {
        let settings_on_disk = SettingsOnDisk::new();
        settings_on_disk.write("data/projects/demo/config.toml", project_config);

        assert_eq!(settings_on_disk.load_project().unwrap().sync(), policy);
    }
}

#[test]
fn sync_that_no_stage_knows_is_refused_with_the_accepted_values() {
    let declared = declare_in_project_config(
        &SettingsOnDisk::new(),
        "sync = \"squash\"",
        "sync".to_owned(),
    );

    let SettingsError::InvalidValue { location, expected } = &declared.refusal else {
        panic!("{}", declared.refusal);
    };
    assert_eq!(location.field(), declared.field);
    assert_eq!(location.file(), declared.file);
    assert_eq!(*expected, "\"rebase\", \"merge\" or \"ask\"");
}

#[test]
fn sync_belongs_to_the_config_of_a_project() {
    let declared = declare_in_shared_config(
        &SettingsOnDisk::new(),
        &format!("sync = \"rebase\"\n{SHARED_CONFIG}"),
        "sync".to_owned(),
    );

    assert!(
        matches!(declared.refusal, SettingsError::UnknownField { .. }),
        "{}",
        declared.refusal
    );
}

#[test]
fn list_of_tables_of_a_later_stage_is_refused_like_a_section() {
    let settings_on_disk = SettingsOnDisk::new();

    let declared = declare_in_project_config(
        &settings_on_disk,
        "[[schedule]]\ncron = \"0 3 * * *\"",
        "schedule".to_owned(),
    );

    assert!(
        matches!(declared.refusal, SettingsError::LaterStageField { .. }),
        "{}",
        declared.refusal
    );
}

#[test]
fn model_agent_is_allowed_in_a_role_that_no_step_names() {
    let settings_on_disk = SettingsOnDisk::new();
    settings_on_disk.write(
        "data/workflows/feature.toml",
        "name = \"feature\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Реализуй.\"",
    );

    let template = settings_on_disk.find_feature_template().unwrap();

    assert_eq!(template.steps().len(), 1);
}
