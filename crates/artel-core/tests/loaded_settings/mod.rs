use std::fs;

use artel_core::data_directory::DataDirectory;
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_worktree::CopySettings;

pub fn loaded(config: &str) -> ProjectSettings {
    let temporary_directory = tempfile::tempdir().unwrap();
    let shared_settings = SharedSettings::load(
        &temporary_directory.path().join("config"),
        temporary_directory.path(),
    )
    .unwrap();
    let project_directory = DataDirectory::at(temporary_directory.path().join("data"))
        .project_directory("demo")
        .unwrap();
    let config_file = project_directory.config_file();
    fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    fs::write(config_file, config).unwrap();
    let settings = ProjectSettings::load(&project_directory, &shared_settings)
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    CopySettings::from_section(settings.worktree_section())
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    settings
}
