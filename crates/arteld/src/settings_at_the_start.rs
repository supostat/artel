use std::path::Path;

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{KeptSharedConfig, SharedConfig, SharedSettings};
use artel_core::unaccepted_files::UnacceptedFiles;
use artel_proto::EventKind;

use crate::accepted_on_record::AcceptedOnRecord;
use crate::daemon_error::DaemonError;
use crate::earlier_daemon::EarlierDaemon;
use crate::open_files_question::OpenFilesQuestion;
use crate::what_was_accepted::WhatWasAccepted;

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

struct SettingsBeforeTheAnswer {
    shared_config: SharedConfig,
    settings: SharedSettings,
    accepted_files: AcceptedFiles,
    what_was_accepted: WhatWasAccepted,
}

impl SettingsOnTheDisk<'_> {
    pub fn compared_with_the_accepted_by(
        self,
        earlier_daemon: EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let Some(on_record) = &earlier_daemon.accepted else {
            return self
                .compared_with_nothing_on_record(&earlier_daemon.that_served_unknown_projects());
        };
        let accepted = self.accepted_on(on_record);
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
            return self.accepted_with(accepted_files, &earlier_daemon);
        }
        self.known_from(accepted)
            .compared_with_the_disk(&earlier_daemon)
    }

    fn compared_with_nothing_on_record(
        self,
        earlier_daemon: &EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let mut accepted_files = AcceptedFiles::not_recorded(self.data_directory);
        let without_a_shared_config = self.shared_config.before_it_appeared();
        let found_files = accepted_files.found_on_the_disk()?;
        let there_is_nothing_to_ask_about = self.shared_config == without_a_shared_config
            && found_files.are_only_what_arteld_wrote_itself();
        if there_is_nothing_to_ask_about {
            accepted_files.accept(found_files)?;
            return self.accepted_with(accepted_files, earlier_daemon);
        }
        SettingsBeforeTheAnswer {
            shared_config: without_a_shared_config,
            settings: self.settings,
            accepted_files,
            what_was_accepted: WhatWasAccepted::NotRecorded,
        }
        .compared_with_the_disk(earlier_daemon)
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

    fn known_from(self, accepted: AcceptedEarlier) -> SettingsBeforeTheAnswer {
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
        SettingsBeforeTheAnswer {
            shared_config,
            settings,
            accepted_files,
            what_was_accepted: if losses.is_empty() {
                WhatWasAccepted::Known
            } else {
                WhatWasAccepted::Lost {
                    reason: losses.join(", "),
                }
            },
        }
    }

    fn accepted_with(
        self,
        accepted_files: AcceptedFiles,
        earlier_daemon: &EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let accepted = AcceptedOnRecord::of(&self.shared_config, &accepted_files)?;
        let closed_question = earlier_daemon
            .files_question
            .is_some()
            .then(|| question_closed_without_an_answer(None, accepted.revision.clone()));
        let change = accepted.change_since(earlier_daemon.accepted_in_every_journal());
        Ok(SettingsAtTheStart {
            shared_config: self.shared_config,
            settings: self.settings,
            accepted_files,
            files_question: None,
            events: closed_question.into_iter().chain(change).collect(),
        })
    }
}

impl SettingsBeforeTheAnswer {
    fn compared_with_the_disk(
        self,
        earlier_daemon: &EarlierDaemon,
    ) -> Result<SettingsAtTheStart, DaemonError> {
        let Self {
            shared_config,
            settings,
            accepted_files,
            what_was_accepted,
        } = self;
        let found = UnacceptedFiles::found_beside(&shared_config, &accepted_files)?;
        let accepted = match &what_was_accepted {
            WhatWasAccepted::Known => Some(AcceptedOnRecord::of(&shared_config, &accepted_files)?),
            WhatWasAccepted::Lost { .. } | WhatWasAccepted::NotRecorded => None,
        };
        let recorded_question = earlier_daemon.files_question.as_ref();
        let mut events = Vec::new();
        let files_question = match (found, recorded_question) {
            (None, None) => None,
            (None, Some(_)) => {
                let revision = AcceptedOnRecord::revision_of(&accepted_files)?;
                events.push(question_closed_without_an_answer(
                    Some(revision.clone()),
                    revision,
                ));
                None
            }
            (Some(files), Some(recorded)) => Some(OpenFilesQuestion::about(
                files,
                recorded.at_work.clone(),
                what_was_accepted,
            )),
            (Some(files), None) => {
                let question =
                    OpenFilesQuestion::about(files, earlier_daemon.at_work(), what_was_accepted);
                events.push(EventKind::UnacceptedFilesFound {
                    files: question.files().names(),
                    at_work: question.at_work(),
                });
                Some(question)
            }
        };
        events.extend(accepted.and_then(|accepted| {
            accepted.change_since(earlier_daemon.accepted_in_every_journal())
        }));
        Ok(SettingsAtTheStart {
            shared_config,
            settings,
            accepted_files,
            files_question,
            events,
        })
    }
}

fn question_closed_without_an_answer(
    revision_before: Option<String>,
    revision_after: String,
) -> EventKind {
    EventKind::UnacceptedFilesDecided {
        choice: None,
        revision_before,
        revision_after,
        rejected: None,
    }
}
