use artel_core::visible_line::visible_line;
use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChosenAnswer,
    ListedAttention, ResponseError,
};

use super::{Answer, Daemon};
use crate::daemon_error::DaemonError;
use crate::foreign_finding::ForeignFinding;
use crate::unseen_foreign_lines::UnseenForeignLines;

const LONGEST_OUTPUT_IN_LINES: usize = 200;

impl Daemon {
    pub(super) fn questions_about_the_journals(&self) -> Result<Vec<ListedAttention>, DaemonError> {
        let mut questions = Vec::new();
        for (project, unseen) in &self.unseen_foreign_lines {
            if let Some(open_item) = unseen.open_item() {
                questions.push(ListedAttention {
                    subject: AttentionSubject::Journal {
                        project: project.clone(),
                    },
                    number: open_item,
                    step: None,
                    reason: AttentionReason::ForeignLines,
                    question: format!(
                        "Something other than arteld changed the journal of project `{project}`. \
                         Have you looked at what was found?"
                    ),
                    options: vec![AttentionOption {
                        id: UnseenForeignLines::SEEN.to_owned(),
                        label: "I have looked at it".to_owned(),
                    }],
                    recommended: None,
                    rationale: None,
                    output: Some(self.shown_findings(project, unseen)?),
                });
            }
        }
        Ok(questions)
    }

    pub(super) fn answer_about_the_journal(
        &mut self,
        project: &str,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<Answer, ResponseError> {
        self.put_every_day_of_the_journals_in_order();
        let seen = self
            .unseen_foreign_lines
            .get(project)
            .ok_or_else(|| DaemonError::UnknownProject {
                project: project.to_owned(),
            })?
            .answered(attention, answer)
            .map_err(|refusal| DaemonError::JournalAnswer {
                project: project.to_owned(),
                refusal,
            })?;
        self.record_kind(project, seen)?;
        Answer::of(AnsweredAttention::Recorded)
    }

    fn shown_findings(
        &self,
        project: &str,
        unseen: &UnseenForeignLines,
    ) -> Result<String, DaemonError> {
        let mut shown = Vec::new();
        for finding in unseen.findings_from_the_last() {
            shown.extend(self.shown_finding(project, finding)?);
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
        finding: &ForeignFinding,
    ) -> Result<Vec<String>, DaemonError> {
        let mut shown = vec![finding.summary()];
        if let Some(foreign_lines) = &finding.foreign_lines {
            shown.extend(
                self.text_for_the_human(project, foreign_lines)?
                    .lines()
                    .map(|line| format!("  {}", visible_line(line.as_bytes()))),
            );
        }
        Ok(shown)
    }
}
