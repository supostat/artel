use std::iter;

use artel_core::visible_line::{visible_line, visible_path};
use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChosenAnswer,
    ListedAttention, ResponseError,
};

use super::{Answer, Daemon};
use crate::accepted_journal::AcceptedJournal;
use crate::daemon_error::DaemonError;
use crate::journal_finding::JournalFinding;
use crate::lines_taken_without_a_check::LinesTakenWithoutACheck;
use crate::open_journal_question::OpenJournalQuestion;
use crate::unverified_journal::UnverifiedJournal;

const LONGEST_OUTPUT_IN_LINES: usize = 200;
const INTERRUPTED_CHECK: &str = "an interrupted readiness check is cleared away after you accept \
                                 the journal, by the accepted settings";

impl Daemon {
    pub(super) fn questions_about_the_journals(&self) -> Result<Vec<ListedAttention>, DaemonError> {
        let mut questions = Vec::new();
        for (project, question) in &self.journal_questions {
            if let Some(open_item) = question.open_item() {
                let (reason, asked, option) = match question.unverified_journal() {
                    Some(unverified) => (
                        AttentionReason::UnverifiedJournal,
                        format!(
                            "arteld cannot verify the journal of project `{project}` in the data \
                             directory {}: {}. New work and the closing of tasks wait for your \
                             answer. Do you accept the journal as it is now?",
                            visible_path(self.data_directory.root()),
                            unverified.cause()
                        ),
                        AttentionOption {
                            id: OpenJournalQuestion::ACCEPT.to_owned(),
                            label: "Accept the journal".to_owned(),
                        },
                    ),
                    None => (
                        AttentionReason::ForeignLines,
                        format!(
                            "Something other than arteld changed the journal of project \
                             `{project}`. Have you looked at what was found?"
                        ),
                        AttentionOption {
                            id: OpenJournalQuestion::SEEN.to_owned(),
                            label: "I have looked at it".to_owned(),
                        },
                    ),
                };
                questions.push(ListedAttention {
                    subject: AttentionSubject::Journal {
                        project: project.clone(),
                    },
                    number: open_item,
                    step: None,
                    reason,
                    question: asked,
                    options: vec![option],
                    recommended: None,
                    rationale: None,
                    output: Some(self.shown_findings(project, question)?),
                });
            }
        }
        Ok(questions)
    }

    pub(super) fn waits_for_an_answer_about_the_journal(&self, project: &str) -> bool {
        self.projects_with_an_unverified_journal()
            .any(|waiting| waiting == project)
    }

    pub(super) fn projects_with_an_unverified_journal(&self) -> impl Iterator<Item = &String> {
        self.journal_questions
            .iter()
            .filter(|(_, question)| question.unverified_journal().is_some())
            .map(|(project, _)| project)
    }

    pub(super) fn answer_about_the_journal(
        &mut self,
        project: &str,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<Answer, ResponseError> {
        self.put_every_day_of_the_journals_in_order();
        let answered = self
            .journal_questions
            .get(project)
            .ok_or_else(|| DaemonError::UnknownProject {
                project: project.to_owned(),
            })?
            .answered(attention, answer)
            .map_err(|refusal| DaemonError::JournalAnswer {
                project: project.to_owned(),
                refusal,
            })?;
        let work_waited = self.waits_for_an_answer_about_the_journal(project);
        self.record_kind(project, answered)?;
        if work_waited {
            self.at_work_since_the_last_look
                .insert(UnverifiedJournal::somebody_it_may_hide(project));
            self.end_the_survivors_of_the_unverified_journal(project);
            self.go_on_after_the_earlier_daemon()?;
        }
        Answer::of(AnsweredAttention::Recorded)
    }

    pub(super) fn accepted_journal_with_the_event(
        &self,
        project: &str,
        sequence_number: u64,
    ) -> Option<AcceptedJournal> {
        self.journal_questions
            .get(project)?
            .accepted_with_the_event(sequence_number)
    }

    fn end_the_survivors_of_the_unverified_journal(&self, project: &str) {
        if let Some(question) = self.journal_questions.get(project) {
            question.end_the_survivors();
        }
    }

    fn shown_findings(
        &self,
        project: &str,
        question: &OpenJournalQuestion,
    ) -> Result<String, DaemonError> {
        let mut shown = Vec::new();
        for finding in question.findings_as_shown() {
            shown.extend(self.shown_finding(project, finding)?);
            if let Some(lines) = question.lines_taken_without_a_check_at(finding) {
                shown.extend(shown_survivors(lines));
                if self.holds_an_interrupted_check_until_the_answer(project) {
                    shown.push(INTERRUPTED_CHECK.to_owned());
                }
                shown.extend(shown_beside_the_question(project, lines)?);
            }
            if shown.len() > LONGEST_OUTPUT_IN_LINES {
                shown.truncate(LONGEST_OUTPUT_IN_LINES);
                shown.push(format!(
                    "more was found: look for `foreign_lines_found` in `artel feed --project {project}`"
                ));
                break;
            }
        }
        Ok(shown.join("\n"))
    }

    fn shown_finding(
        &self,
        project: &str,
        finding: &JournalFinding,
    ) -> Result<Vec<String>, DaemonError> {
        let mut shown = vec![finding.summary()];
        if let Some(foreign_lines) = finding.foreign_lines() {
            shown.extend(
                self.text_for_the_human(project, foreign_lines)?
                    .lines()
                    .map(shown_line),
            );
        }
        Ok(shown)
    }
}

fn shown_survivors(lines: &LinesTakenWithoutACheck) -> Vec<String> {
    let survivors = lines.processes.survivors_seen_now();
    if survivors.is_empty() {
        return Vec::new();
    }
    let number_of_all = format!(
        "processes these lines name that still run: {}, they end after you accept the journal",
        survivors.len()
    );
    iter::once(number_of_all)
        .chain(
            survivors
                .iter()
                .map(|survivor| shown_line(&survivor.to_string())),
        )
        .collect()
}

fn shown_beside_the_question(
    project: &str,
    lines: &LinesTakenWithoutACheck,
) -> Result<Vec<String>, DaemonError> {
    let written = lines
        .as_written_in_the_day_file()
        .map_err(|source| DaemonError::UnwritableFrame { source })?;
    let mut shown = vec![lines.summary(project)];
    shown.extend(written.iter().map(|line| shown_line(line)));
    Ok(shown)
}

fn shown_line(line: &str) -> String {
    format!("  {}", visible_line(line.as_bytes()))
}
