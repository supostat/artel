use std::fs;
use std::path::{Component, Path, PathBuf};

use artel_proto::BodyReference;
use jiff::civil::Date;

use super::JournalError;

pub(super) struct BodyStore {
    bodies_directory: PathBuf,
}

impl BodyStore {
    pub(super) fn new(bodies_directory: PathBuf) -> Self {
        Self { bodies_directory }
    }

    pub(super) fn store(
        &self,
        day: Date,
        sequence_number: u64,
        body: &[u8],
    ) -> Result<BodyReference, JournalError> {
        let day_directory = self.bodies_directory.join(day.to_string());
        fs::create_dir_all(&day_directory).map_err(JournalError::io(&day_directory))?;
        let file_name = format!("{sequence_number}.txt");
        let path = day_directory.join(&file_name);
        fs::write(&path, body).map_err(JournalError::io(&path))?;
        Ok(BodyReference::new(format!("{day}/{file_name}")))
    }

    pub(super) fn read(&self, reference: &BodyReference) -> Result<Vec<u8>, JournalError> {
        let path_inside_store = Path::new(reference.as_str());
        let stays_inside_store = path_inside_store
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
        if !stays_inside_store {
            return Err(JournalError::BodyReferenceOutsideStore {
                reference: reference.as_str().to_owned(),
            });
        }
        let path = self.bodies_directory.join(path_inside_store);
        fs::read(&path).map_err(JournalError::io(&path))
    }
}
