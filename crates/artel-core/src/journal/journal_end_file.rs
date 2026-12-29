use super::JournalError;
use super::journal_end::JournalEnd;
use crate::daemon_record::RecordFile;

pub(super) struct JournalEndFile {
    file: RecordFile,
    content: Option<Vec<u8>>,
}

impl JournalEndFile {
    pub(super) fn at(file: RecordFile) -> Self {
        Self {
            file,
            content: None,
        }
    }

    pub(super) fn read(&mut self) -> Option<JournalEnd> {
        self.content = self.file.content();
        self.content.as_deref().and_then(JournalEnd::written_in)
    }

    pub(super) fn advance_to<Written>(
        &mut self,
        end: String,
        write_the_journal: impl FnOnce() -> Result<Written, JournalError>,
    ) -> Result<Written, JournalError> {
        let end = end.into_bytes();
        self.file
            .write(&end)
            .map_err(JournalError::io(&self.file.path()))?;
        let written = write_the_journal().inspect_err(|_| self.take_back())?;
        self.content = Some(end);
        Ok(written)
    }

    fn take_back(&self) {
        let _the_next_write_replaces_what_is_left = match &self.content {
            Some(content) => self.file.write(content),
            None => self.file.remove(),
        };
    }
}
