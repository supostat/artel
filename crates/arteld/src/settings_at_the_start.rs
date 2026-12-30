use std::path::Path;

use artel_core::data_directory::{AcceptedFiles, ConfigRevision, DataDirectory};
use artel_core::settings::{KeptSharedConfig, SharedConfig, SharedSettings};
use artel_core::unaccepted_files::UnacceptedFiles;
use artel_proto::EventKind;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::daemon_error::DaemonError;
use crate::earlier_daemon::EarlierDaemon;
use crate::open_files_question::OpenFilesQuestion;

const NOTHING_IS_RECORDED: &str = "the journal does not tell which files were accepted";

pub struct SettingsAtTheStart {
    pub shared_config: SharedConfig,
    pub settings: SharedSettings,
    pub accepted_files: AcceptedFiles,
    pub files_question: Option<OpenFilesQuestion>,
    pub events: Vec<EventKind>,
}

pub struct SettingsOnTheDisk<'daemon> {
    pub shared_config: SharedConfig,
    pub settings: SharedSettings,
    pub data_directory: &'daemon DataDirectory,
    pub home_directory: &'daemon Path,
}

struct AcceptedEarlier {
    revision: String,
    files: Result<AcceptedFiles, String>,
    shared: Result<(SharedConfig, SharedSettings), String>,
}

impl SettingsOnTheDisk<'_> {
    pub fn compared_with_the_accepted_by(
        self,
        earlier_daemon: EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let Some(accepted) = self.accepted_by(&earlier_daemon)? else {
            let accepted_files = AcceptedFiles::taken_from_the_disk(self.data_directory)?;
            return Ok(self.accepted_with(accepted_files, &earlier_daemon));
        };
        let earlier_daemon = match &accepted.shared {
            Ok((_, settings)) => earlier_daemon.that_served(settings),
            Err(_) => earlier_daemon.that_served_unknown_projects(),
        };
        let only_the_human_could_change_the_files = earlier_daemon.files_question.is_none()
            && earlier_daemon.left_nobody_who_could_change_the_files();
        if only_the_human_could_change_the_files {
            let accepted_files = match accepted.files {
                Ok(mut accepted_files) => {
                    let found_files = accepted_files.found_on_the_disk()?;
                    accepted_files.accept(found_files)?;
                    accepted_files
                }
                Err(_) => AcceptedFiles::taken_from_the_disk(self.data_directory)?,
            };
            return Ok(self.accepted_with(accepted_files, &earlier_daemon));
        }
        self.waiting_for_an_answer(accepted, &earlier_daemon)
    }

    fn accepted_by(
        &self,
        earlier_daemon: &EarlierDaemon,
    ) -> Result<Option<AcceptedEarlier>, DaemonError> {
        if let Some(on_record) = &earlier_daemon.accepted {
            return Ok(Some(self.accepted_on(on_record)));
        }
        let revision = match &earlier_daemon.files_question {
            Some(question) => Some(question.accepted_revision.clone()),
            None if earlier_daemon.left_an_unverified_journal() => {
                ConfigRevision::last_in(self.data_directory)?
                    .map(|revision| revision.commit().to_owned())
            }
            None => None,
        };
        Ok(revision.map(|revision| AcceptedEarlier {
            revision,
            files: Err(NOTHING_IS_RECORDED.to_owned()),
            shared: Err(NOTHING_IS_RECORDED.to_owned()),
        }))
    }

    fn accepted_on(&self, on_record: &AcceptedOnRecord) -> AcceptedEarlier {
        AcceptedEarlier {
            revision: on_record.revision.clone(),
            files: AcceptedFiles::recorded_as(
                self.data_directory,
                &on_record.revision,
                &on_record.files_sha256,
            )
            .map_err(|loss| loss.to_string()),
            shared: KeptSharedConfig::in_the(self.data_directory)
                .recorded_as(
                    on_record.shared_config_sha256.as_deref(),
                    &self.shared_config,
                )
                .map_err(|loss| loss.to_string())
                .and_then(|shared_config| {
                    let settings = SharedSettings::of(&shared_config, self.home_directory)
                        .map_err(|failure| failure.to_string())?;
                    Ok((shared_config, settings))
                }),
        }
    }

    fn accepted_with(
        self,
        accepted_files: AcceptedFiles,
        earlier_daemon: &EarlierDaemon,
    ) -> SettingsAtTheStart {
        let change = AcceptedOnRecord::of(&self.shared_config, &accepted_files)
            .change_since(earlier_daemon.accepted_in_every_journal());
        SettingsAtTheStart {
            shared_config: self.shared_config,
            settings: self.settings,
            accepted_files,
            files_question: None,
            events: change.into_iter().collect(),
        }
    }

    fn waiting_for_an_answer(
        self,
        accepted: AcceptedEarlier,
        earlier_daemon: &EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let mut losses = Vec::new();
        let accepted_files = accepted.files.unwrap_or_else(|loss| {
            losses.push(loss.clone());
            AcceptedFiles::lost(self.data_directory, &accepted.revision, loss)
        });
        let (shared_config, settings) = match accepted.shared {
            Ok(shared) => shared,
            Err(loss) => {
                losses.push(loss.clone());
                (
                    SharedConfig::lost(self.shared_config.file(), loss),
                    self.settings,
                )
            }
        };
        losses.dedup();
        let found = UnacceptedFiles::found_beside(&shared_config, &accepted_files)?;
        let recorded_question = earlier_daemon.files_question.as_ref();
        let mut events = Vec::new();
        let files_question = match (found, recorded_question) {
            (None, None) => None,
            (None, Some(_)) => {
                let revision = accepted_files.revision().commit().to_owned();
                events.push(EventKind::UnacceptedFilesDecided {
                    choice: None,
                    revision_before: revision.clone(),
                    revision_after: revision,
                    rejected: None,
                });
                None
            }
            (Some(files), Some(recorded)) => {
                Some(OpenFilesQuestion::about(files, recorded.at_work.clone()))
            }
            (Some(files), None) => {
                let question = OpenFilesQuestion::about(files, earlier_daemon.at_work());
                events.push(EventKind::UnacceptedFilesFound {
                    files: question.files().names(),
                    at_work: question.at_work(),
                });
                Some(question)
            }
        };
        if losses.is_empty() {
            events.extend(
                AcceptedOnRecord::of(&shared_config, &accepted_files)
                    .change_since(earlier_daemon.accepted_in_every_journal()),
            );
        }
        Ok(SettingsAtTheStart {
            shared_config,
            settings,
            accepted_files,
            files_question: files_question.map(|question| question.with_losses(&losses)),
            events,
        })
    }
}
