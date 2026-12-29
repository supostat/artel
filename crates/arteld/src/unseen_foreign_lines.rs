use artel_proto::{ChosenAnswer, Event, EventKind};

use crate::foreign_finding::ForeignFinding;
use crate::journal_answer_refusal::JournalAnswerRefusal;

#[derive(Default)]
pub struct UnseenForeignLines {
    findings: Vec<ForeignFinding>,
}

impl UnseenForeignLines {
    pub const SEEN: &'static str = "seen";

    pub fn of(events: &[Event]) -> Self {
        let mut unseen = Self::default();
        for event in events {
            unseen.apply(event);
        }
        unseen
    }

    pub fn apply(&mut self, event: &Event) {
        if let EventKind::ForeignLinesSeen { found } = event.occurrence.kind {
            self.findings.retain(|finding| finding.number > found);
        }
        self.findings.extend(ForeignFinding::told_by(event));
    }

    pub fn open_item(&self) -> Option<u64> {
        self.findings.last().map(|finding| finding.number)
    }

    pub fn findings_from_the_last(&self) -> impl Iterator<Item = &ForeignFinding> {
        self.findings.iter().rev()
    }

    pub fn answered(
        &self,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<EventKind, JournalAnswerRefusal> {
        let Some(open_item) = self.open_item() else {
            return Err(JournalAnswerRefusal::NothingIsAsked);
        };
        if attention != open_item {
            return Err(JournalAnswerRefusal::NotTheOpenItem {
                attention,
                open_item,
            });
        }
        match answer {
            ChosenAnswer::Option(option) if option == Self::SEEN => {
                Ok(EventKind::ForeignLinesSeen { found: open_item })
            }
            ChosenAnswer::Option(option) => {
                Err(JournalAnswerRefusal::NoSuchOption { attention, option })
            }
            ChosenAnswer::Text(_) => Err(JournalAnswerRefusal::AnswerInWords { attention }),
        }
    }
}
