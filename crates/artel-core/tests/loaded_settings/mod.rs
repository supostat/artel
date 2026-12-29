use std::fs;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{ProjectSettings, SharedSettings};
use artel_worktree::CopySettings;

pub fn loaded(config: &str) -> ProjectSettings {
    let temporary_directory = tempfile::tempdir().unwrap();
    let shared_settings = SharedSettings::load(
        &temporary_directory.path().join("config"),
        temporary_directory.path(),
    )
    .unwrap();
    let data_directory =
        DataDirectory::initialize(temporary_directory.path().join("data")).unwrap();
    let project_directory = data_directory.project_directory("demo").unwrap();
    let config_file = project_directory.config_file();
    fs::create_dir_all(config_file.parent().unwrap()).unwrap();
    fs::write(config_file, config).unwrap();
    let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
    let settings = ProjectSettings::load(&project_directory, &shared_settings, &accepted_files)
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    CopySettings::from_section(settings.worktree_section())
        .unwrap_or_else(|refusal| panic!("{refusal}\n{config}"));
    settings
}
