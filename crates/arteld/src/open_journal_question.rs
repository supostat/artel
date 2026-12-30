use artel_proto::{ChosenAnswer, Event, EventKind};

use crate::accepted_journal::AcceptedJournal;
use crate::answer_refusal::AnswerRefusal;
use crate::journal_finding::JournalFinding;
use crate::lines_taken_without_a_check::LinesTakenWithoutACheck;
use crate::processes_named_without_a_check::ProcessesNamedWithoutACheck;
use crate::unverified_journal::UnverifiedJournal;

#[derive(Default)]
pub struct OpenJournalQuestion {
    findings: Vec<JournalFinding>,
    lines_taken_without_a_check: Option<LinesTakenWithoutACheck>,
    accepted: Option<AcceptedJournal>,
}

impl OpenJournalQuestion {
    pub const SEEN: &'static str = "seen";
    pub const ACCEPT: &'static str = "accept";

    pub fn of(events: &[Event]) -> Self {
        let mut question = Self {
            lines_taken_without_a_check: LinesTakenWithoutACheck::among(events),
            ..Self::default()
        };
        for event in events {
            question.apply(event);
        }
        question
    }

    pub fn apply(&mut self, event: &Event) {
        self.take_in_what_became_of_the_answer(event);
        if let EventKind::ForeignLinesSeen { found }
        | EventKind::UnverifiedJournalAccepted { found } = event.occurrence.kind
        {
            self.findings.retain(|finding| finding.number() > found);
        }
        self.findings.extend(JournalFinding::told_by(event));
    }

    fn take_in_what_became_of_the_answer(&mut self, event: &Event) {
        match event.occurrence.kind {
            EventKind::UnverifiedJournalAccepted { .. } => {
                if let Some(unverified) = self.unverified_journal() {
                    self.accepted = Some(AcceptedJournal {
                        found_by_event: unverified.number,
                        accepted_at: event.occurrence.time,
                        survivors_may_still_run: true,
                    });
                }
            }
            EventKind::ForeignLinesFound { .. } => {}
            _ => {
                if let Some(accepted) = &mut self.accepted {
                    accepted.survivors_may_still_run = false;
                }
            }
        }
    }

    pub fn accepted_with_the_event(&self, sequence_number: u64) -> Option<AcceptedJournal> {
        self.accepted
            .filter(|accepted| accepted.has_the_unverified_event(sequence_number))
    }

    pub fn open_item(&self) -> Option<u64> {
        self.findings.last().map(JournalFinding::number)
    }

    pub fn unverified_journal(&self) -> Option<&UnverifiedJournal> {
        self.findings_from_the_last()
            .find_map(JournalFinding::unverified_journal)
    }

    pub fn processes_that_may_still_run(&self) -> Option<&ProcessesNamedWithoutACheck> {
        self.unverified_journal()?;
        self.lines_taken_without_a_check
            .as_ref()
            .map(|lines| &lines.processes)
            .filter(|processes| !processes.are_none())
    }

    pub fn survivors_may_have_outlived_the_answer(&self) -> bool {
        self.accepted
            .is_some_and(|accepted| accepted.survivors_may_still_run)
    }

    pub fn end_the_survivors_of_a_cleanup_cut_short(&self) {
        if self.survivors_may_have_outlived_the_answer() {
            self.end_the_survivors();
        }
    }

    pub fn end_the_survivors(&self) {
        if let Some(lines) = &self.lines_taken_without_a_check {
            lines.processes.end_the_survivors();
        }
    }

    fn findings_from_the_last(&self) -> impl Iterator<Item = &JournalFinding> {
        self.findings.iter().rev()
    }

    pub fn findings_as_shown(&self) -> impl Iterator<Item = &JournalFinding> {
        let (with_lines_to_look_at, others): (Vec<_>, Vec<_>) = self
            .findings_from_the_last()
            .partition(|finding| self.lines_taken_without_a_check_at(finding).is_some());
        with_lines_to_look_at.into_iter().chain(others)
    }

    pub fn lines_taken_without_a_check_at(
        &self,
        finding: &JournalFinding,
    ) -> Option<&LinesTakenWithoutACheck> {
        self.lines_taken_without_a_check
            .as_ref()
            .filter(|lines| lines.found_by_event == finding.number())
    }

    pub fn answered(
        &self,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<EventKind, AnswerRefusal> {
        let Some(open_item) = self.open_item() else {
            return Err(AnswerRefusal::NothingIsAsked);
        };
        if attention != open_item {
            return Err(AnswerRefusal::NotTheOpenItem {
                attention,
                open_item,
            });
        }
        let (only_option, closing) = if self.unverified_journal().is_some() {
            (
                Self::ACCEPT,
                EventKind::UnverifiedJournalAccepted { found: open_item },
            )
        } else {
            (Self::SEEN, EventKind::ForeignLinesSeen { found: open_item })
        };
        match answer {
            ChosenAnswer::Option(option) if option == only_option => Ok(closing),
            ChosenAnswer::Option(option) => Err(AnswerRefusal::NoSuchOption { attention, option }),
            ChosenAnswer::Text(_) => Err(AnswerRefusal::AnswerInWords { attention }),
        }
    }
}
