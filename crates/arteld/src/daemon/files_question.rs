use std::collections::BTreeSet;
use std::mem;
use std::path::Path;
use std::time::Duration;

use artel_agents::LaunchOwner;
use artel_core::settings::KeptSharedConfig;
use artel_core::unaccepted_files::{AffectedProjects, UnacceptedFiles};
use artel_core::visible_line::{visible_line, visible_path};
use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChoiceAboutFiles,
    ChosenAnswer, EventKind, ListedAttention, ResponseError,
};
use jiff::Timestamp;
use tokio::time::Instant;

use super::{Answer, Daemon};
use crate::accepted_on_record::AcceptedOnRecord;
use crate::answer_refusal::AnswerRefusal;
use crate::daemon_error::DaemonError;
use crate::open_files_question::OpenFilesQuestion;
use crate::open_processes_question::OpenProcessesQuestion;
use crate::unverified_journal::UnverifiedJournal;
use crate::what_was_accepted::WhatWasAccepted;

const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(5);
const MOST_FILES_SHOWN: usize = 200;
const LONGEST_DIFFERENCE_IN_LINES: usize = 200;

impl Daemon {
    pub fn next_look_at_the_files(&self) -> Instant {
        self.next_look_at_the_files
    }

    pub fn look_at_the_files_in_time(&mut self) {
        self.next_look_at_the_files = Instant::now() + TIME_BETWEEN_LOOKS;
        let somebody_worked = !self.at_work_since_the_last_look.is_empty()
            || !self
                .launched_processes
                .nobody_worked_since_the_last_question()
            || self.projects_with_an_unverified_journal().next().is_some()
            || self.processes_question.is_some();
        if somebody_worked {
            self.look_at_the_files_and_go_on();
        }
    }

    pub(super) fn look_at_the_files_and_go_on(&mut self) {
        if self.a_look_lets_the_tasks_go_on() {
            self.drive_every_task();
        }
    }

    fn a_look_lets_the_tasks_go_on(&mut self) -> bool {
        self.take_in_the_changes_of_the_settings()
            .unwrap_or_else(|failure| {
                eprintln!("arteld: the changes of the settings are not taken in: {failure}");
                false
            })
    }

    pub(super) fn take_in_the_changes_of_the_settings(&mut self) -> Result<bool, DaemonError> {
        let at_work_before_the_look = self.at_work_since_the_last_question();
        let unknown_processes = self.unknown_processes();
        self.at_work_since_the_last_look
            .extend(at_work_before_the_look);
        self.at_work_since_the_last_look
            .extend(unknown_processes.iter().cloned());
        let found = UnacceptedFiles::found_beside(&self.shared_config, &self.accepted_files)?;
        let mut at_work = mem::replace(&mut self.at_work_since_the_last_look, unknown_processes);
        let Some(files) = found else {
            return self.close_the_question_whose_files_came_back();
        };
        if let Some(question) = &mut self.files_question {
            let waited_before = question.affected_projects();
            question.take_in(files, at_work);
            return Ok(question.affected_projects() != waited_before);
        }
        self.at_work_since_the_last_look = self.at_work_since_the_last_question();
        let unknown_processes = self.unknown_processes();
        self.at_work_since_the_last_look.extend(unknown_processes);
        at_work.extend(self.at_work_since_the_last_look.iter().cloned());
        if at_work.is_empty() {
            let settings_changed = self.accept(files)?;
            self.go_on_with_the_accepted(&settings_changed)?;
            return Ok(true);
        }
        let question = OpenFilesQuestion::about(files, at_work, WhatWasAccepted::Known);
        let found = EventKind::UnacceptedFilesFound {
            files: question.files().names(),
            at_work: question.at_work(),
        };
        self.files_question = Some(question);
        self.record_in_every_journal(&found, None)?;
        Ok(false)
    }

    fn at_work_since_the_last_question(&self) -> BTreeSet<String> {
        let launched = self
            .launched_processes
            .owners_at_work_since_the_last_question();
        let hidden = self.projects_with_an_unverified_journal();
        let without_their_keepers = self
            .processes_question
            .as_ref()
            .map(OpenProcessesQuestion::agents)
            .unwrap_or_default();
        launched
            .iter()
            .map(LaunchOwner::to_string)
            .chain(hidden.map(|project| UnverifiedJournal::somebody_it_may_hide(project)))
            .chain(without_their_keepers)
            .collect()
    }

    pub(super) fn question_about_the_files(&self) -> Option<ListedAttention> {
        let question = self.files_question.as_ref()?;
        let waiting = self.projects_that_wait(&question.affected_projects());
        let (asked, label_of_the_acceptance) = match question.what_was_accepted() {
            WhatWasAccepted::Known => (
                format!(
                    "Files with settings changed while processes of artel worked: {}. \
                     The changes have no force until you answer. {waiting}. \
                     Do you accept the changes?",
                    visible_line(question.at_work().join(", ").as_bytes())
                ),
                "Accept the changes",
            ),
            WhatWasAccepted::Lost { reason } => (
                format!(
                    "arteld cannot tell what changed in the files with settings: {reason}. \
                     The files have no force until you answer. {waiting}. \
                     Do you accept the files as they are now?"
                ),
                "Accept the changes",
            ),
            WhatWasAccepted::NotRecorded => (
                format!(
                    "arteld has no record of the settings you accepted, so the shared config \
                     and the files with settings in the data directory {} are shown whole. \
                     They have no force until you answer. {waiting}. \
                     Do you accept the files as they are now?",
                    visible_path(self.data_directory.root())
                ),
                "Accept the settings",
            ),
        };
        let mut options = vec![AttentionOption {
            id: OpenFilesQuestion::ACCEPT.to_owned(),
            label: label_of_the_acceptance.to_owned(),
        }];
        if question.has_the_accepted_to_put_back() {
            options.push(AttentionOption {
                id: OpenFilesQuestion::REVERT.to_owned(),
                label: "Put the accepted files back".to_owned(),
            });
        }
        Some(ListedAttention {
            subject: AttentionSubject::Settings,
            number: question.files().item(),
            step: None,
            reason: AttentionReason::UnacceptedFiles,
            question: asked,
            options,
            recommended: None,
            rationale: None,
            output: Some(self.shown_changes(question.files())),
        })
    }

    pub(super) fn the_question_about_the_files_is_shown(&mut self) {
        if let Some(question) = &mut self.files_question {
            question.is_shown();
        }
    }

    pub(super) fn answer_about_the_files(
        &mut self,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<Answer, ResponseError> {
        let (files, choice) = self
            .files_question
            .as_ref()
            .ok_or(AnswerRefusal::NothingIsAsked)
            .and_then(|question| {
                Ok((
                    question.files().clone(),
                    question.choice(attention, answer)?,
                ))
            })
            .map_err(|refusal| DaemonError::SettingsAnswer { refusal })?;
        let answered = match choice {
            ChoiceAboutFiles::Accept => self.accept_the_shown(files),
            ChoiceAboutFiles::Revert => self.put_the_accepted_back_in_place_of(&files),
        };
        self.drive_every_task();
        Answer::of(answered?)
    }

    pub(super) fn refuse_to_write_over_a_change_of_the_shared_config(
        &self,
    ) -> Result<(), DaemonError> {
        let waits = self
            .files_question
            .as_ref()
            .is_some_and(OpenFilesQuestion::is_about_the_shared_config);
        if waits {
            return Err(DaemonError::SharedConfigWaitsForAnAnswer);
        }
        Ok(())
    }

    pub(super) fn waits_for_an_answer_about_files(&self, project: &str) -> bool {
        self.files_question
            .as_ref()
            .is_some_and(|question| question.affected_projects().include(project))
    }

    fn accept_the_shown(
        &mut self,
        files: UnacceptedFiles,
    ) -> Result<AnsweredAttention, DaemonError> {
        let shown = self.shown_changes(&files);
        let revision_before = self.accepted_revision();
        let settings_changed = self.accept(files)?;
        self.files_question = None;
        let decided =
            self.decided_about_the_files(Some(ChoiceAboutFiles::Accept), revision_before, None)?;
        self.record_in_every_journal(&decided, Some(shown.as_bytes()))?;
        self.go_on_with_the_accepted(&settings_changed)?;
        Ok(AnsweredAttention::Recorded)
    }

    fn put_the_accepted_back_in_place_of(
        &mut self,
        files: &UnacceptedFiles,
    ) -> Result<AnsweredAttention, DaemonError> {
        files.refuse_what_cannot_be_put_back(&self.data_directory)?;
        let shown = self.shown_changes(files);
        let rejected = files.save_as_rejected(&self.accepted_files)?;
        files.put_the_accepted_back(&self.accepted_files)?;
        self.files_question = None;
        let decided = self.decided_about_the_files(
            Some(ChoiceAboutFiles::Revert),
            self.accepted_revision(),
            Some(rejected.clone()),
        )?;
        self.record_in_every_journal(&decided, Some(shown.as_bytes()))?;
        Ok(AnsweredAttention::WithRejectedFiles { rejected })
    }

    fn close_the_question_whose_files_came_back(&mut self) -> Result<bool, DaemonError> {
        let files_are_back = self
            .files_question
            .as_ref()
            .is_some_and(OpenFilesQuestion::has_the_accepted_to_put_back);
        if !files_are_back {
            return Ok(false);
        }
        let decided = self.decided_about_the_files(None, self.accepted_revision(), None)?;
        self.record_in_every_journal(&decided, None)?;
        self.files_question = None;
        Ok(true)
    }

    fn accept(&mut self, files: UnacceptedFiles) -> Result<EventKind, DaemonError> {
        let shared_config_changed = files.change_the_shared_config();
        let the_accepted_was_unknown = self
            .files_question
            .as_ref()
            .is_some_and(|question| !question.has_the_accepted_to_put_back());
        let (found_shared_config, found_files) = files.into_found();
        let opened_settings = if shared_config_changed {
            Some(self.open_the_settings_of(found_shared_config)?)
        } else {
            None
        };
        self.accepted_files.accept(found_files)?;
        if let Some(opened_settings) = opened_settings {
            self.serve(opened_settings);
        }
        Ok(EventKind::SettingsChanged {
            shared_config_sha256: self
                .shared_config
                .sha256()
                .filter(|_| shared_config_changed || the_accepted_was_unknown),
            accepted_files_sha256: Some(self.accepted_files.sha256()),
        })
    }

    fn go_on_with_the_accepted(&mut self, settings_changed: &EventKind) -> Result<(), DaemonError> {
        self.record_in_every_journal(settings_changed, None)?;
        self.keep_the_accepted_shared_config()?;
        self.mark_the_accepted_settings()?;
        self.cancel_the_readiness_checks_nobody_leads()
    }

    pub(super) fn keep_the_accepted_shared_config(&self) -> Result<(), DaemonError> {
        Ok(KeptSharedConfig::in_the(&self.data_directory).keep(&self.shared_config)?)
    }

    pub(super) fn mark_the_accepted_settings(&self) -> Result<(), DaemonError> {
        let accepted = AcceptedOnRecord::of(&self.shared_config, &self.accepted_files)?;
        Ok(self
            .daemon_record
            .keep_the_accepted_settings(&accepted.marked_at(Timestamp::now()))?)
    }

    fn decided_about_the_files(
        &self,
        choice: Option<ChoiceAboutFiles>,
        revision_before: Option<String>,
        rejected: Option<String>,
    ) -> Result<EventKind, DaemonError> {
        Ok(EventKind::UnacceptedFilesDecided {
            choice,
            revision_before,
            revision_after: AcceptedOnRecord::revision_of(&self.accepted_files)?,
            rejected,
        })
    }

    pub(super) fn accepted_revision(&self) -> Option<String> {
        self.accepted_files
            .revision()
            .map(|revision| revision.commit().to_owned())
    }

    pub(super) fn projects_that_wait(&self, affected: &AffectedProjects) -> String {
        if *affected == AffectedProjects::Every {
            return "Every project waits for the answer".to_owned();
        }
        let waiting: Vec<String> = self
            .settings
            .projects()
            .filter(|registered| affected.include(registered.name()))
            .map(|registered| format!("`{}`", registered.name()))
            .collect();
        match waiting.as_slice() {
            [] => "No registered project waits for the answer".to_owned(),
            [project] => format!("Project {project} waits for the answer"),
            projects => format!("Projects {} wait for the answer", projects.join(", ")),
        }
    }

    fn shown_changes(&self, files: &UnacceptedFiles) -> String {
        let mut shown = files.summaries();
        let files_left_out = shown.len().saturating_sub(MOST_FILES_SHOWN);
        shown.truncate(MOST_FILES_SHOWN);
        if files_left_out > 0 {
            shown.push(format!("{files_left_out} more files"));
        }
        let difference = files.difference(LONGEST_DIFFERENCE_IN_LINES);
        let is_whole = files_left_out == 0 && difference.is_whole();
        shown.extend(difference.lines);
        if difference.lines_left_out > 0 {
            shown.push(format!("{} more lines", difference.lines_left_out));
        }
        if !is_whole {
            shown.push(match files.trees_to_compare(&self.accepted_files) {
                Ok([accepted, found]) => format!(
                    "see everything with: git -C {} diff --text --no-ext-diff --no-textconv \
                     {accepted} {found}",
                    quoted_for_the_shell(self.data_directory.root())
                ),
                Err(failure) => format!("the whole difference is not kept in git: {failure}"),
            });
        }
        shown.join("\n")
    }
}

fn quoted_for_the_shell(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}
