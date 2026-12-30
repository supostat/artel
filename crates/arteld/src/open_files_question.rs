use std::collections::BTreeSet;

use artel_core::unaccepted_files::{AffectedProjects, UnacceptedFiles};
use artel_proto::{ChoiceAboutFiles, ChosenAnswer};

use crate::answer_refusal::AnswerRefusal;
use crate::what_was_accepted::WhatWasAccepted;

pub struct OpenFilesQuestion {
    files: UnacceptedFiles,
    at_work: BTreeSet<String>,
    what_was_accepted: WhatWasAccepted,
    was_shown: bool,
}

impl OpenFilesQuestion {
    pub const ACCEPT: &'static str = "accept";
    pub const REVERT: &'static str = "revert";

    pub fn about(
        files: UnacceptedFiles,
        at_work: BTreeSet<String>,
        what_was_accepted: WhatWasAccepted,
    ) -> Self {
        Self {
            files,
            at_work,
            what_was_accepted,
            was_shown: false,
        }
    }

    pub fn take_in(&mut self, files: UnacceptedFiles, at_work: BTreeSet<String>) {
        if self.files == files {
            return;
        }
        self.files = files;
        self.at_work.extend(at_work);
        self.was_shown = false;
    }

    pub fn is_shown(&mut self) {
        self.was_shown = true;
    }

    pub fn files(&self) -> &UnacceptedFiles {
        &self.files
    }

    pub fn at_work(&self) -> Vec<String> {
        self.at_work.iter().cloned().collect()
    }

    pub fn what_was_accepted(&self) -> &WhatWasAccepted {
        &self.what_was_accepted
    }

    pub fn has_the_accepted_to_put_back(&self) -> bool {
        self.what_was_accepted == WhatWasAccepted::Known
    }

    pub fn affected_projects(&self) -> AffectedProjects {
        if self.has_the_accepted_to_put_back() {
            self.files.affected_projects()
        } else {
            AffectedProjects::Every
        }
    }

    pub fn is_about_the_shared_config(&self) -> bool {
        !self.has_the_accepted_to_put_back() || self.files.change_the_shared_config()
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
                Self::REVERT if self.has_the_accepted_to_put_back() => Ok(ChoiceAboutFiles::Revert),
                _ => Err(AnswerRefusal::NoSuchOption { attention, option }),
            },
            ChosenAnswer::Text(_) => Err(AnswerRefusal::AnswerInWords { attention }),
        }
    }
}
