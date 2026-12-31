use std::collections::BTreeSet;

use artel_agents::LeftProcess;
use artel_core::daemon_record::{KeeperNote, LostKeeperNotes};
use artel_proto::{ChoiceAboutProcesses, ChosenAnswer};

use crate::agents_told_by_notes::agents_told_by;
use crate::answer_refusal::AnswerRefusal;

pub struct OpenProcessesQuestion {
    notes: LostKeeperNotes,
    shown: Option<BTreeSet<LeftProcess>>,
}

impl OpenProcessesQuestion {
    pub const END: &'static str = "end";
    pub const LEAVE: &'static str = "leave";
    pub const CONTINUE: &'static str = "continue";

    pub fn about(notes: LostKeeperNotes) -> Self {
        Self { notes, shown: None }
    }

    pub fn take_in(&mut self, note: KeeperNote) {
        self.notes.add(note);
        self.shown = None;
    }

    pub fn notes(&self) -> &LostKeeperNotes {
        &self.notes
    }

    pub fn agents(&self) -> BTreeSet<String> {
        agents_told_by(&self.notes)
    }

    pub fn those_its_agents_may_have_left(&self, left: Vec<LeftProcess>) -> Vec<LeftProcess> {
        left.into_iter()
            .filter(|process| {
                self.notes
                    .may_have_left_a_process_started_at(process.started_at)
            })
            .collect()
    }

    pub fn is_shown_with(&mut self, left: Vec<LeftProcess>) {
        self.shown = Some(left.into_iter().collect());
    }

    pub fn choice(
        &self,
        attention: u64,
        answer: ChosenAnswer,
        left_now: &[LeftProcess],
    ) -> Result<ChoiceAboutProcesses, AnswerRefusal> {
        let open_item = self.notes.item();
        if attention != open_item {
            return Err(AnswerRefusal::NotTheOpenItem {
                attention,
                open_item,
            });
        }
        let not_shown = AnswerRefusal::ProcessesNotShown { attention };
        let Some(shown) = &self.shown else {
            return Err(not_shown);
        };
        let option = match answer {
            ChosenAnswer::Option(option) => option,
            ChosenAnswer::Text(_) => return Err(AnswerRefusal::AnswerInWords { attention }),
        };
        let everyone_was_shown = left_now.iter().all(|process| shown.contains(process));
        match option.as_str() {
            Self::LEAVE if !shown.is_empty() => Ok(ChoiceAboutProcesses::Leave),
            Self::END if !shown.is_empty() && everyone_was_shown => Ok(ChoiceAboutProcesses::End),
            Self::CONTINUE if shown.is_empty() && everyone_was_shown => {
                Ok(ChoiceAboutProcesses::Continue)
            }
            Self::END | Self::CONTINUE if !everyone_was_shown => Err(not_shown),
            _ => Err(AnswerRefusal::NoSuchOption { attention, option }),
        }
    }
}
