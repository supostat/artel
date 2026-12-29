mod task_in_journal;

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{ProjectSettings, SettingsError, SharedSettings};
use artel_core::workflow::WorkflowTemplate;
use artel_proto::{Event, EventKind, TaskStep};
use serde_json::{Value, json};
use task_in_journal::TaskInJournal;
use tempfile::TempDir;

const SHARED_CONFIG: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[roles]
implement = ["claude"]
"#;

struct SettingsOnDisk {
    temporary_directory: TempDir,
}

impl SettingsOnDisk {
    fn with_project_config(project_config: &str) -> Self {
        let settings_on_disk = Self {
            temporary_directory: tempfile::tempdir().unwrap(),
        };
        settings_on_disk.write("config/config.toml", SHARED_CONFIG);
        settings_on_disk.write("data/projects/demo/config.toml", project_config);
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

    fn load_project(&self) -> Result<ProjectSettings, SettingsError> {
        let shared_settings =
            SharedSettings::load(&self.path("config"), &self.path("home")).unwrap();
        let data_directory = DataDirectory::initialize(self.path("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        ProjectSettings::load(&project_directory, &shared_settings, &accepted_files)
    }

    fn find_feature_template(&self) -> Result<WorkflowTemplate, SettingsError> {
        let data_directory = DataDirectory::initialize(self.path("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        let project_settings = self.load_project().unwrap();
        WorkflowTemplate::find(
            "feature",
            &project_directory,
            &accepted_files,
            project_settings.roles(),
        )
    }
}

fn project_settings_of(project_config: &str) -> ProjectSettings {
    SettingsOnDisk::with_project_config(project_config)
        .load_project()
        .unwrap()
}

fn feature_of_one_step(step_fields: &str) -> String {
    format!(
        "name = \"feature\"\n\n[[step]]\nid = \"implement\"\ninstruction = \"Реализуй.\"\n{step_fields}\n"
    )
}

fn step_refusal(step_fields: &str) -> SettingsError {
    let settings_on_disk = SettingsOnDisk::with_project_config("");
    settings_on_disk.write(
        "data/workflows/feature.toml",
        &feature_of_one_step(step_fields),
    );
    settings_on_disk.find_feature_template().unwrap_err()
}

fn steps_of_the_created_task(events: &[Event]) -> &[TaskStep] {
    let EventKind::TaskCreated { steps, .. } = &events[0].occurrence.kind else {
        panic!("{:?}", events[0]);
    };
    steps
}

fn assert_refuses_the_value_of(refusal: &SettingsError, field: &str) {
    assert!(
        matches!(refusal, SettingsError::InvalidValue { .. }),
        "{refusal}"
    );
    let message = refusal.to_string();
    assert!(
        message.contains(&format!("field `{field}` of ")),
        "{message}"
    );
    assert!(message.contains("ms, s, m or h"), "{message}");
}

#[test]
fn project_without_limits_gets_the_defaults() {
    for project_config in [
        "",
        "[gate]\noutput_tail = 50\n\n[worktree]\nbase = \"main\"",
    ] {
        let project_settings = project_settings_of(project_config);

        assert_eq!(
            project_settings.turn_timeout(),
            Duration::from_secs(60 * 60)
        );
        assert_eq!(
            project_settings.idle_timeout(),
            Duration::from_secs(10 * 60)
        );
        assert_eq!(
            project_settings.gate_timeout(),
            Duration::from_secs(15 * 60)
        );
        assert_eq!(
            project_settings.copy_script_timeout(),
            Duration::from_secs(30 * 60)
        );
        assert_eq!(
            project_settings.quick_check_timeout(),
            Duration::from_secs(60)
        );
    }
}

#[test]
fn each_limit_is_read_from_its_own_field() {
    let project_settings = project_settings_of(
        r#"
turn_timeout = "2h"
idle_timeout = "90s"

[gate]
timeout = "20m"
quick_timeout = "45s"

[worktree]
timeout = "1500ms"
"#,
    );

    assert_eq!(
        project_settings.turn_timeout(),
        Duration::from_secs(2 * 60 * 60)
    );
    assert_eq!(project_settings.idle_timeout(), Duration::from_secs(90));
    assert_eq!(
        project_settings.gate_timeout(),
        Duration::from_secs(20 * 60)
    );
    assert_eq!(
        project_settings.copy_script_timeout(),
        Duration::from_millis(1_500)
    );
    assert_eq!(
        project_settings.quick_check_timeout(),
        Duration::from_secs(45)
    );
}

#[test]
fn limit_of_the_copy_scripts_does_not_reach_the_settings_of_the_copy() {
    let project_settings =
        project_settings_of("[worktree]\nsetup = [\"make deps\"]\ntimeout = \"5m\"");

    let keys: Vec<&String> = project_settings.worktree_section().keys().collect();
    assert_eq!(keys, ["setup"]);
}

#[test]
fn value_that_is_not_a_whole_number_with_a_unit_is_refused_by_field() {
    for value in [
        "\"0s\"",
        "\"0ms\"",
        "\"1.5h\"",
        "\"15\"",
        "\"15d\"",
        "\"15 m\"",
        "\"15M\"",
        "\"1h30m\"",
        "\"-5m\"",
        "\"+5m\"",
        "\"m\"",
        "\"\"",
        "\"18446744073709551615h\"",
        "\"99999999999999999999s\"",
        "15",
        "1.5",
        "true",
    ] {
        for (project_config, field) in [
            (format!("turn_timeout = {value}"), "turn_timeout"),
            (format!("idle_timeout = {value}"), "idle_timeout"),
            (format!("[gate]\ntimeout = {value}"), "gate.timeout"),
            (
                format!("[gate]\nquick_timeout = {value}"),
                "gate.quick_timeout",
            ),
            (format!("[worktree]\ntimeout = {value}"), "worktree.timeout"),
        ] {
            let refusal = SettingsOnDisk::with_project_config(&project_config)
                .load_project()
                .unwrap_err();

            assert_refuses_the_value_of(&refusal, field);
        }
        assert_refuses_the_value_of(
            &step_refusal(&format!("timeout = {value}")),
            "step[1].timeout",
        );
    }
}

#[test]
fn limit_of_a_step_is_recorded_in_the_creation_of_the_task() {
    let task = TaskInJournal::created_from(&feature_of_one_step(
        "gate = [\"cargo test\"]\ntimeout = \"45m\"",
    ));

    let events = task.events();
    let [implement] = steps_of_the_created_task(&events) else {
        panic!("{:?}", events[0]);
    };
    assert_eq!(implement.gate_timeout_milliseconds, Some(45 * 60 * 1_000));
    assert_eq!(
        serde_json::to_value(implement).unwrap()["timeout"],
        json!(45 * 60 * 1_000)
    );
}

#[test]
fn step_without_a_limit_is_written_and_read_as_in_the_older_journals() {
    let task = TaskInJournal::created_from(&feature_of_one_step("gate = [\"cargo test\"]"));

    let events = task.events();
    let [implement] = steps_of_the_created_task(&events) else {
        panic!("{:?}", events[0]);
    };
    let written: Value = serde_json::to_value(implement).unwrap();
    assert_eq!(written.get("timeout"), None);
    let read_back: TaskStep = serde_json::from_value(written).unwrap();
    assert_eq!(read_back.gate_timeout_milliseconds, None);
}
