use std::collections::BTreeSet;
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::{LeftProcess, end_the_processes_with_their_descendants};
use artel_core::daemon_record::{KeeperNote, LostKeeperNotes};
use artel_core::visible_line::visible_line;
use artel_proto::{
    AnsweredAttention, AttentionOption, AttentionReason, AttentionSubject, ChoiceAboutProcesses,
    ChosenAnswer, EventKind, ListedAttention, ResponseError,
};

use super::{Answer, Daemon};
use crate::agents_told_by_notes::agent_told_by;
use crate::answer_refusal::AnswerRefusal;
use crate::daemon_error::DaemonError;
use crate::names_of_unknown_processes::names_of_the_unknown;
use crate::open_processes_question::OpenProcessesQuestion;

const LONGEST_END_OF_THE_PROCESSES: Duration = Duration::from_secs(3);
const TIME_BETWEEN_LOOKS_AT_THE_PROCESSES: Duration = Duration::from_millis(5);

impl Daemon {
    pub(super) fn ask_about_the_processes_left_without(&mut self, note: KeeperNote) {
        self.processes_question
            .get_or_insert_with(|| OpenProcessesQuestion::about(LostKeeperNotes::default()))
            .take_in(note);
    }

    pub(super) fn waits_for_an_answer_about_processes(&self, project: &str) -> bool {
        self.processes_question
            .as_ref()
            .is_some_and(|question| question.notes().affected_projects().include(project))
    }

    pub(super) fn unknown_processes(&self) -> BTreeSet<String> {
        names_of_the_unknown(&self.launched_processes.left_processes())
    }

    pub(super) fn record_the_unknown_processes(
        &mut self,
        processes: BTreeSet<String>,
    ) -> Result<(), DaemonError> {
        if processes.is_empty() {
            return Ok(());
        }
        let found = EventKind::UnknownProcessesFound {
            processes: processes.into_iter().collect(),
        };
        self.record_in_every_journal(&found, None)
    }

    pub(super) fn processes_left_by_the_lost_agents(&self) -> Vec<LeftProcess> {
        self.processes_question
            .as_ref()
            .map(|question| {
                question.those_its_agents_may_have_left(self.launched_processes.left_processes())
            })
            .unwrap_or_default()
    }

    pub(super) fn question_about_the_processes(
        &self,
        left: &[LeftProcess],
    ) -> Option<ListedAttention> {
        let question = self.processes_question.as_ref()?;
        let waiting = self.projects_that_wait(&question.notes().affected_projects());
        let told = told_about_the_keepers(question);
        let (asked, options) = if left.is_empty() {
            (
                "No process that they may have left is running. Do you want to go on?",
                vec![option(OpenProcessesQuestion::CONTINUE, "Go on")],
            )
        } else {
            (
                "The processes below may have been left by them. Do you want to end these \
                 processes?",
                vec![
                    option(OpenProcessesQuestion::END, "End the processes and go on"),
                    option(
                        OpenProcessesQuestion::LEAVE,
                        "Leave the processes running and go on",
                    ),
                ],
            )
        };
        Some(ListedAttention {
            subject: AttentionSubject::Processes,
            number: question.notes().item(),
            step: None,
            reason: AttentionReason::AgentKeeperLost,
            question: format!("{told}. {waiting}. {asked}"),
            options,
            recommended: None,
            rationale: None,
            output: (!left.is_empty()).then(|| shown_processes(left)),
        })
    }

    pub(super) fn the_question_about_the_processes_is_shown_with(
        &mut self,
        left: Vec<LeftProcess>,
    ) {
        if let Some(question) = &mut self.processes_question {
            question.is_shown_with(left);
        }
    }

    pub(super) fn answer_about_the_processes(
        &mut self,
        attention: u64,
        answer: ChosenAnswer,
    ) -> Result<Answer, ResponseError> {
        let left = self.processes_left_by_the_lost_agents();
        let choice = self
            .processes_question
            .as_ref()
            .ok_or(AnswerRefusal::NothingIsAsked)
            .and_then(|question| question.choice(attention, answer, &left))
            .map_err(|refusal| DaemonError::ProcessesAnswer { refusal })?;
        let ended = match choice {
            ChoiceAboutProcesses::End => ended_in_time(&left),
            ChoiceAboutProcesses::Leave | ChoiceAboutProcesses::Continue => Vec::new(),
        };
        let answered = self.close_the_question_about_the_processes(choice, ended, &left);
        self.drive_every_task();
        Answer::of(answered?)
    }

    fn close_the_question_about_the_processes(
        &mut self,
        choice: ChoiceAboutProcesses,
        ended: Vec<u32>,
        left: &[LeftProcess],
    ) -> Result<AnsweredAttention, DaemonError> {
        let shown = (!left.is_empty()).then(|| shown_processes(left));
        self.record_in_every_journal(
            &EventKind::LeftProcessesDecided { choice, ended },
            shown.as_deref().map(str::as_bytes),
        )?;
        let notes_on_the_disk = self.daemon_record.keeper_notes();
        if let Some(question) = &self.processes_question {
            for note in question.notes().readable() {
                notes_on_the_disk.remove(note)?;
            }
            for name in question.notes().unreadable() {
                notes_on_the_disk.put_aside_the_unreadable(name)?;
            }
        }
        self.processes_question = None;
        Ok(AnsweredAttention::Recorded)
    }
}

fn told_about_the_keepers(question: &OpenProcessesQuestion) -> String {
    let agents: Vec<String> = question
        .notes()
        .readable()
        .iter()
        .map(agent_told_by)
        .collect();
    let unreadable: Vec<String> = question
        .notes()
        .unreadable()
        .map(|name| format!("`{}`", visible_line(name.as_encoded_bytes())))
        .collect();
    let killed = match agents.as_slice() {
        [] => None,
        [agent] => Some(format!("The keeper of {agent} was killed")),
        agents => Some(format!("The keepers of {} were killed", agents.join(", "))),
    };
    let untold = match unreadable.as_slice() {
        [] => None,
        names => Some(format!(
            "arteld cannot read who was kept by the notes {}",
            names.join(", ")
        )),
    };
    let told: Vec<String> = killed.into_iter().chain(untold).collect();
    visible_line(told.join(". ").as_bytes())
}

fn option(id: &str, label: &str) -> AttentionOption {
    AttentionOption {
        id: id.to_owned(),
        label: label.to_owned(),
    }
}

fn shown_processes(left: &[LeftProcess]) -> String {
    let lines: Vec<String> = left
        .iter()
        .map(|process| visible_line(process.to_string().as_bytes()))
        .collect();
    lines.join("\n")
}

fn ended_in_time(left: &[LeftProcess]) -> Vec<u32> {
    let mut ended = end_the_processes_with_their_descendants(left);
    let deadline = Instant::now() + LONGEST_END_OF_THE_PROCESSES;
    while left.iter().any(LeftProcess::still_runs) && Instant::now() < deadline {
        thread::sleep(TIME_BETWEEN_LOOKS_AT_THE_PROCESSES);
    }
    ended.retain(|pid| {
        !left
            .iter()
            .any(|process| process.pid == *pid && process.still_runs())
    });
    ended.sort_unstable();
    ended
}
