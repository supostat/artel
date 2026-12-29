use std::fs;
use std::path::PathBuf;

use artel_core::daemon_record::DaemonRecord;
use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::journal::Journal;
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_core::workflow::WorkflowTemplate;
use jiff::Timestamp;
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

pub struct DemoProject {
    _temporary_directory: TempDir,
    pub journal: Journal,
    pub feature_template: WorkflowTemplate,
    pub settings: ProjectSettings,
    pub opened_at: Timestamp,
}

impl DemoProject {
    pub fn with_feature_template(feature_template: &str) -> Self {
        Self::with_config_and_feature_template("", feature_template)
    }

    pub fn with_config_and_feature_template(project_config: &str, feature_template: &str) -> Self {
        let temporary_directory = tempfile::tempdir().unwrap();
        let config_directory = temporary_directory.path().join("config");
        write_file(config_directory.join("config.toml"), SHARED_CONFIG);
        write_file(
            temporary_directory
                .path()
                .join("data/workflows/feature.toml"),
            feature_template,
        );
        write_file(
            temporary_directory
                .path()
                .join("data/projects/demo/config.toml"),
            project_config,
        );
        let home_directory = temporary_directory.path().join("home");
        let shared_settings = SharedSettings::load(&config_directory, &home_directory).unwrap();
        let data_directory =
            DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        let project_settings =
            ProjectSettings::load(&project_directory, &shared_settings, &accepted_files).unwrap();
        let feature_template = WorkflowTemplate::find(
            "feature",
            &project_directory,
            &accepted_files,
            project_settings.roles(),
        )
        .unwrap();
        let opened_at: Timestamp = "2026-12-23T10:00:00Z".parse().unwrap();
        let daemon_record = DaemonRecord::read(&config_directory, &home_directory).unwrap();
        let journal = Journal::begin(&project_directory, &daemon_record, opened_at).unwrap();
        Self {
            _temporary_directory: temporary_directory,
            journal,
            feature_template,
            settings: project_settings,
            opened_at,
        }
    }
}

fn write_file(path: PathBuf, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
