use std::path::{Path, PathBuf};

use artel_core::daemon_record::DaemonRecord;
use artel_core::settings::{SettingsError, SharedSettings};
use artel_core::visible_line::{visible_line, visible_path};

use crate::console_error::ConsoleError;

pub struct DataDirectoryOfArteld {
    pub path: PathBuf,
    pub warning: Option<String>,
}

impl DataDirectoryOfArteld {
    pub fn find(config_directory: &Path, home_directory: &Path) -> Result<Self, ConsoleError> {
        let record = DaemonRecord::read(config_directory, home_directory)?;
        let settings = SharedSettings::load(config_directory, home_directory);
        match record.data_directory() {
            Some(kept) => Ok(Self {
                path: kept.to_owned(),
                warning: warning_about(&settings, kept),
            }),
            None => Ok(Self {
                path: settings?.data_directory().to_owned(),
                warning: None,
            }),
        }
    }
}

fn warning_about(settings: &Result<SharedSettings, SettingsError>, kept: &Path) -> Option<String> {
    match settings {
        Ok(settings) if settings.data_directory() == kept => None,
        Ok(settings) => Some(format!(
            "by the shared config the data directory is {}, but arteld keeps its data in {}: \
             looking for arteld there",
            visible_path(settings.data_directory()),
            visible_path(kept)
        )),
        Err(error) => Some(format!(
            "looking for arteld in {}, where it keeps its data: \
             the shared config cannot be read: {}",
            visible_path(kept),
            visible_lines(&error.to_string())
        )),
    }
}

fn visible_lines(text: &str) -> String {
    text.lines()
        .map(|line| visible_line(line.as_bytes()))
        .collect::<Vec<_>>()
        .join("\n")
}
