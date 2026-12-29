use std::collections::BTreeSet;

use artel_agents::LaunchOwner;
use artel_core::unaccepted_files::UnacceptedFiles;
use artel_proto::{ChoiceAboutFiles, ChosenAnswer};

use crate::answer_refusal::AnswerRefusal;

pub struct OpenFilesQuestion {
    files: UnacceptedFiles,
    owners_at_work: BTreeSet<LaunchOwner>,
    was_shown: bool,
}

impl OpenFilesQuestion {
    pub const ACCEPT: &'static str = "accept";
    pub const REVERT: &'static str = "revert";

    pub fn about(files: UnacceptedFiles, owners_at_work: BTreeSet<LaunchOwner>) -> Self {
        Self {
            files,
            owners_at_work,
            was_shown: false,
        }
    }

    pub fn take_in(&mut self, files: UnacceptedFiles, owners_at_work: BTreeSet<LaunchOwner>) {
        if self.files == files {
            return;
        }
        self.files = files;
        self.owners_at_work.extend(owners_at_work);
        self.was_shown = false;
    }

    pub fn is_shown(&mut self) {
        self.was_shown = true;
    }

    pub fn files(&self) -> &UnacceptedFiles {
        &self.files
    }

    pub fn owners_at_work(&self) -> Vec<String> {
        self.owners_at_work
            .iter()
            .map(LaunchOwner::to_string)
            .collect()
    }

    pub fn choice(
        &self,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<ChoiceAboutFiles, AnswerRefusal> {
        let open_item = self.files.item();
        if attention != open_item {
            return Err(AnswerRefusal::NotTheOpenItem {
                attention,
                open_item,
            });
        }
        if !self.was_shown {
            return Err(AnswerRefusal::NotShown { attention });
        }
        match answer {
            ChosenAnswer::Option(option) => match option.as_str() {
                Self::ACCEPT => Ok(ChoiceAboutFiles::Accept),
                Self::REVERT => Ok(ChoiceAboutFiles::Revert),
                _ => Err(AnswerRefusal::NoSuchOption { attention, option }),
            },
            ChosenAnswer::Text(_) => Err(AnswerRefusal::AnswerInWords { attention }),
        }
    }
}
