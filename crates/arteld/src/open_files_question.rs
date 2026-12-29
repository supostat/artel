use std::collections::BTreeSet;

use artel_core::unaccepted_files::{AffectedProjects, UnacceptedFiles};
use artel_proto::{ChoiceAboutFiles, ChosenAnswer};

use crate::answer_refusal::AnswerRefusal;

pub struct OpenFilesQuestion {
    files: UnacceptedFiles,
    at_work: BTreeSet<String>,
    loss_of_the_accepted: Option<String>,
    was_shown: bool,
}

impl OpenFilesQuestion {
    pub const ACCEPT: &'static str = "accept";
    pub const REVERT: &'static str = "revert";

    pub fn about(files: UnacceptedFiles, at_work: BTreeSet<String>) -> Self {
        Self {
            files,
            at_work,
            loss_of_the_accepted: None,
            was_shown: false,
        }
    }

    pub fn with_losses(self, losses: &[String]) -> Self {
        Self {
            loss_of_the_accepted: (!losses.is_empty()).then(|| losses.join(", ")),
            ..self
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

    pub fn loss_of_the_accepted(&self) -> Option<&str> {
        self.loss_of_the_accepted.as_deref()
    }

    pub fn affected_projects(&self) -> AffectedProjects {
        if self.loss_of_the_accepted.is_some() {
            return AffectedProjects::Every;
        }
        self.files.affected_projects()
    }

    pub fn is_about_the_shared_config(&self) -> bool {
        self.loss_of_the_accepted.is_some() || self.files.change_the_shared_config()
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
                Self::REVERT if self.loss_of_the_accepted.is_none() => Ok(ChoiceAboutFiles::Revert),
                _ => Err(AnswerRefusal::NoSuchOption { attention, option }),
            },
            ChosenAnswer::Text(_) => Err(AnswerRefusal::AnswerInWords { attention }),
        }
    }
}
