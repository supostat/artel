use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use artel_agents::harness_tools::HarnessToolCall;
use artel_agents::{AgentRouter, Casting, EventDraft, SessionEvent, SessionLimits};
use artel_core::settings::{AgentDescription, ProjectSettings};
use artel_core::task::{Effect, ReadySignal, SessionOpening, TaskCommand};
use artel_proto::{
    CopyScript, Event, EventKind, Occurrence, ProviderFailure, ShownCopy, TaskAddress,
};
use artel_worktree::{Checkpoint, CopyError, CopySettings, ProjectCopies};
use jiff::Timestamp;
use serde_json::json;
use tokio::sync::mpsc;

use super::Daemon;
use crate::agent_session::{AgentSession, engage_and_serve_on_its_own_thread};
use crate::copy_preparation::{CopyInTheJournal, CopyPreparation};
use crate::copy_script_run::CopyScriptRun;
use crate::daemon_error::DaemonError;
use crate::gate_run::GateRun;
use crate::provider_pause::ProviderPause;
use crate::reasons_by_agent::reasons_by_agent;
use crate::session_briefing::SessionBriefing;
use crate::session_command::SessionCommand;
use crate::session_engagement::{EngagedSession, SessionEngagement};
use crate::session_request::SessionRequest;
use crate::task_run::{TaskRun, Work};
use crate::work_report::{WorkNews, WorkReport};

const LONGEST_OPENING_OF_A_SESSION: Duration = Duration::from_secs(120);
const LONGEST_ANSWER_TO_A_CANCEL: Duration = Duration::from_secs(30);

impl Daemon {
    pub fn take_report(&mut self, report: WorkReport) {
        let WorkReport { task, news } = report;
        if !self.tasks.contains_key(&task) {
            return;
        }
        if let Err(failure) = self.take_news(&task, news) {
            self.stall(&task, failure.to_string());
        }
        self.drive(&task);
    }

    pub(super) fn drive_every_task(&mut self) {
        let tasks: Vec<TaskAddress> = self.tasks.keys().cloned().collect();
        for task in &tasks {
            if let Err(failure) = self.record_what_follows_from_the_journal(task) {
                self.stall(task, failure.to_string());
                continue;
            }
            self.let_the_task_move_again(task);
        }
    }

    pub(super) fn let_the_task_move_again(&mut self, task: &TaskAddress) {
        if let Some(run) = self.tasks.get_mut(task) {
            run.stalled = None;
        }
        self.drive(task);
    }

    pub(super) fn handle(
        &mut self,
        task: &TaskAddress,
        command: TaskCommand,
        body: Option<&[u8]>,
    ) -> Result<Vec<Event>, DaemonError> {
        let occurrences = self.run(task)?.state.decide(command, Timestamp::now())?;
        let mut body_of_the_first_event = body.filter(|body| !body.is_empty());
        let mut events = Vec::new();
        for occurrence in occurrences {
            events.push(self.record(&task.project, occurrence, body_of_the_first_event.take())?);
        }
        for event in &events {
            if let EventKind::PermissionDecided { request, option } = &event.occurrence.kind
                && let Some(session) = &self.run(task)?.session
            {
                let _a_closed_session_fails_its_turn_by_itself =
                    session.is_reached(SessionCommand::DecidePermission {
                        request: request.clone(),
                        option: option.clone(),
                    });
            }
        }
        Ok(events)
    }

    pub(super) fn run(&self, task: &TaskAddress) -> Result<&TaskRun, DaemonError> {
        self.journal(&task.project)?;
        self.tasks
            .get(task)
            .ok_or_else(|| DaemonError::NoSuchTask { task: task.clone() })
    }

    pub(super) fn run_mut(&mut self, task: &TaskAddress) -> Result<&mut TaskRun, DaemonError> {
        self.journal(&task.project)?;
        self.tasks
            .get_mut(task)
            .ok_or_else(|| DaemonError::NoSuchTask { task: task.clone() })
    }

    pub(super) fn project_settings(&self, project: &str) -> Result<ProjectSettings, DaemonError> {
        let project_directory = self.data_directory.project_directory(project)?;
        Ok(ProjectSettings::load(&project_directory, &self.settings)?)
    }

    pub(super) fn copies_of(&self, project: &str) -> Result<ProjectCopies, DaemonError> {
        let Some(registered) = self.settings.project(project) else {
            return Err(DaemonError::UnknownProject {
                project: project.to_owned(),
            });
        };
        let project_directory = self.data_directory.project_directory(project)?;
        let project_settings = self.project_settings(project)?;
        Ok(ProjectCopies::new(
            project,
            registered.path(),
            project_directory.worktrees_directory(),
            CopySettings::from_section(project_settings.worktree_section())?,
        ))
    }

    pub(super) fn occurrence_of_task(
        &self,
        task: &TaskAddress,
        kind: EventKind,
    ) -> Result<Occurrence, DaemonError> {
        let current_step = self.run(task)?.state.current_step();
        Ok(Occurrence {
            task: Some(task.task),
            step: current_step.map(|step| step.id.clone()),
            role: current_step.map(|step| step.role.clone()),
            ..Occurrence::new(Timestamp::now(), kind)
        })
    }

    fn record_what_follows_from_the_journal(
        &mut self,
        task: &TaskAddress,
    ) -> Result<(), DaemonError> {
        let consequences = self.run(task)?.state.consequences(Timestamp::now());
        for occurrence in consequences {
            self.record(&task.project, occurrence, None)?;
        }
        Ok(())
    }

    fn stall(&mut self, task: &TaskAddress, reason: String) {
        eprintln!("arteld: task {task} stands still: {reason}");
        if let Some(run) = self.tasks.get_mut(task) {
            run.stalled = Some(reason);
        }
    }

    fn drive(&mut self, task: &TaskAddress) {
        if let Err(failure) = self.start_the_work_the_task_waits_for(task) {
            self.stall(task, failure.to_string());
        }
    }

    fn start_the_work_the_task_waits_for(&mut self, task: &TaskAddress) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let awaited_effect = run.state.pending_effects().into_iter().next();
        run.drop_what_is_no_longer_awaited(awaited_effect.as_ref());
        if run.work.is_some() || run.stalled.is_some() {
            return Ok(());
        }
        match awaited_effect {
            None => Ok(()),
            Some(Effect::WaitForTheProvider { until }) => self.wait_for_the_provider(task, until),
            Some(Effect::PrepareCopy) => self.prepare_copy(task),
            Some(Effect::OpenSession(opening)) => self.open_session(task, opening),
            Some(Effect::StartTurn { turn, .. }) => self.save_checkpoint_before_turn(task, turn),
            Some(Effect::CancelTurn { turn }) => self.cancel_turn(task, turn),
            Some(Effect::RunGate {
                attempt, commands, ..
            }) => self.run_gate(task, attempt, commands),
            Some(Effect::FoldCopy) => self.fold_copy(task),
        }
    }

    fn wait_for_the_provider(
        &mut self,
        task: &TaskAddress,
        until: Timestamp,
    ) -> Result<(), DaemonError> {
        let reports = self.reports.clone();
        self.run_mut(task)?
            .provider_pause
            .get_or_insert_with(|| ProviderPause::begin(until, task.clone(), reports));
        Ok(())
    }

    fn prepare_copy(&mut self, task: &TaskAddress) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let time_limit = self.project_settings(&task.project)?.copy_script_timeout();
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        let title = run.state.title().to_owned();
        let copy_in_the_journal = match run.history.copy() {
            Some(_) => CopyInTheJournal::Recorded,
            None => CopyInTheJournal::Missing,
        };
        let (setup, watch) = CopyScriptRun::with_its_watch(time_limit);
        run.work = Some(Work::PreparingCopy(setup));
        let task = task.clone();
        thread::spawn(move || {
            let preparation =
                CopyPreparation::of(&copies, task.task, &title, copy_in_the_journal, &watch);
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::CopyPrepared(preparation),
            });
        });
        Ok(())
    }

    fn fold_copy(&mut self, task: &TaskAddress) -> Result<(), DaemonError> {
        let copies = self.copies_of(&task.project)?;
        let time_limit = self.project_settings(&task.project)?.copy_script_timeout();
        let reports = self.reports.clone();
        let (teardown, watch) = CopyScriptRun::with_its_watch(time_limit);
        self.run_mut(task)?.work = Some(Work::FoldingCopy {
            _teardown_ends_when_dropped: teardown,
        });
        let task = task.clone();
        thread::spawn(move || {
            let teardown = copy_of_task(&copies, task.task)
                .and_then(|copy| copy.run_script(copies.teardown(), &watch))
                .map_err(|failure| format!("teardown could not run: {failure}"));
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::CopyFolded(teardown),
            });
        });
        Ok(())
    }

    fn open_session(
        &mut self,
        task: &TaskAddress,
        opening: SessionOpening,
    ) -> Result<(), DaemonError> {
        let project_settings = self.project_settings(&task.project)?;
        let share_targets = self.copies_of(&task.project)?.share_targets();
        self.last_session_serial += 1;
        let serial = self.last_session_serial;
        let harness_tools = self.harness_tools_of_session(serial)?;
        let reports = self.reports.clone();
        let run = self.run_mut(task)?;
        let request = SessionRequest {
            roles: project_settings.roles().clone(),
            role: opening.role.clone(),
            casting: casting_of(&opening, run),
            copy_directory: directory_of_the_copy(task, run)?,
            share_targets,
            harness_tools,
            agent_of_the_live_session: run.session.as_ref().map(|session| session.agent.clone()),
            last_session_of_the_task: run.history.last_session().cloned(),
            limits: limits_of_a_session(&project_settings),
        };
        let (commands, received_commands) = mpsc::unbounded_channel();
        run.work = Some(Work::OpeningSession {
            serial,
            opening,
            commands,
            thread_of_the_session: engage_and_serve_on_its_own_thread(
                request,
                task.clone(),
                serial,
                received_commands,
                reports,
            ),
        });
        Ok(())
    }

    fn save_checkpoint_before_turn(
        &mut self,
        task: &TaskAddress,
        turn: u64,
    ) -> Result<(), DaemonError> {
        let run = self.run(task)?;
        let Some(session) = &run.session else {
            let Some(opening) = run.state.session_opening() else {
                return Ok(());
            };
            return self.open_session(task, opening);
        };
        let base_of_the_changes_to_brief_on = if session.briefing_is_due {
            run.history.copy().map(|copy| copy.base.clone())
        } else {
            None
        };
        let project_settings = self.project_settings(&task.project)?;
        let copies = self.copies_of(&task.project)?;
        let reports = self.reports.clone();
        self.run_mut(task)?.work = Some(Work::SavingCheckpoint {
            turn,
            output_tail_lines: project_settings.gate_output_tail(),
            limits: limits_of_a_session(&project_settings),
        });
        let task = task.clone();
        thread::spawn(move || {
            let changes_of_the_copy = copy_of_task(&copies, task.task)
                .and_then(|copy| {
                    copy.save_checkpoint(Checkpoint::BeforeTurn { turn })?;
                    base_of_the_changes_to_brief_on
                        .map(|base| copy.changes_since(&base))
                        .transpose()
                })
                .map_err(|failure| failure.to_string());
            let _daemon_may_be_stopping = reports.send(WorkReport {
                task,
                news: WorkNews::CheckpointSaved {
                    turn,
                    changes_of_the_copy,
                },
            });
        });
        Ok(())
    }

    fn cancel_turn(&mut self, task: &TaskAddress, turn: u64) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        match &mut run.session {
            Some(session) if session.open_turn == Some(turn) => {
                if session.turn_asked_to_cancel != Some(turn) {
                    session.turn_asked_to_cancel = Some(turn);
                    let _a_closed_session_fails_its_turn_by_itself =
                        session.is_reached(SessionCommand::Cancel);
                }
                Ok(())
            }
            _ => {
                self.handle(task, interruption_of_turn(turn, None, Vec::new()), None)?;
                Ok(())
            }
        }
    }

    fn run_gate(
        &mut self,
        task: &TaskAddress,
        attempt: u64,
        commands: Vec<String>,
    ) -> Result<(), DaemonError> {
        let time_limit_of_a_command = match self
            .run(task)?
            .state
            .current_step()
            .and_then(|step| step.gate_timeout_milliseconds)
        {
            Some(milliseconds) => Duration::from_millis(milliseconds),
            None => self.project_settings(&task.project)?.gate_timeout(),
        };
        let reports = self.reports.clone();
        self.last_gate_serial += 1;
        let serial = self.last_gate_serial;
        let run = self.run_mut(task)?;
        let copy_directory = directory_of_the_copy(task, run)?;
        run.work = Some(Work::RunningGate(GateRun::start(
            task.clone(),
            serial,
            attempt,
            &copy_directory,
            commands,
            time_limit_of_a_command,
            reports,
        )));
        Ok(())
    }

    fn take_news(&mut self, task: &TaskAddress, news: WorkNews) -> Result<(), DaemonError> {
        match news {
            WorkNews::CopyPrepared(preparation) => self.take_prepared_copy(task, preparation),
            WorkNews::CopyFolded(teardown) => {
                let run = self.run_mut(task)?;
                if !matches!(run.work, Some(Work::FoldingCopy { .. })) {
                    return Ok(());
                }
                run.work = None;
                let (exit_code, timed_out, output) = match teardown {
                    Ok(outcome) => (
                        outcome.exit_code(),
                        outcome.timed_out(),
                        outcome.output().to_owned(),
                    ),
                    Err(failure) => (None, false, failure),
                };
                self.handle(
                    task,
                    TaskCommand::RecordCopyScript {
                        script: CopyScript::Teardown,
                        exit_code,
                        timed_out,
                    },
                    Some(output.as_bytes()),
                )?;
                Ok(())
            }
            WorkNews::SessionEngaged {
                session,
                engagement,
            } => self.take_engagement(task, session, engagement),
            WorkNews::CheckpointSaved {
                turn,
                changes_of_the_copy,
            } => self.start_turn_from_its_checkpoint(task, turn, changes_of_the_copy),
            WorkNews::GateCommandStarted {
                gate,
                attempt,
                command,
                pid,
                started_at,
            } => {
                let gate_started = EventKind::GateStarted {
                    command,
                    pid,
                    started_at,
                };
                let occurrence = if self.run(task)?.runs_gate(gate) {
                    self.occurrence_of_task(task, gate_started)?
                } else {
                    occurrence_that_came_late(task, gate_started)
                };
                self.record(
                    &task.project,
                    Occurrence {
                        attempt: Some(attempt),
                        ..occurrence
                    },
                    None,
                )?;
                Ok(())
            }
            WorkNews::GateCommandFinished {
                gate,
                attempt,
                command,
                exit_code,
                timed_out,
                duration_milliseconds,
                output,
            } => {
                if self.run(task)?.runs_gate(gate) {
                    self.handle(
                        task,
                        TaskCommand::RecordGateCommand {
                            attempt,
                            command,
                            exit_code,
                            timed_out,
                            duration_milliseconds,
                        },
                        Some(output.as_bytes()),
                    )?;
                    return Ok(());
                }
                let command_of_a_stopped_gate = Occurrence {
                    attempt: Some(attempt),
                    duration_milliseconds: Some(duration_milliseconds),
                    ..occurrence_that_came_late(
                        task,
                        EventKind::GateCommandFinished {
                            command,
                            exit_code,
                            timed_out,
                        },
                    )
                };
                self.record(
                    &task.project,
                    command_of_a_stopped_gate,
                    Some(output.as_bytes()).filter(|output| !output.is_empty()),
                )?;
                Ok(())
            }
            WorkNews::GateFinished {
                gate,
                attempt,
                passed,
            } => {
                let run = self.run_mut(task)?;
                if run.runs_gate(gate) {
                    run.work = None;
                    self.handle(
                        task,
                        TaskCommand::RecordGateFinished { attempt, passed },
                        None,
                    )?;
                    return Ok(());
                }
                let result_of_a_stopped_gate = Occurrence {
                    attempt: Some(attempt),
                    ..occurrence_that_came_late(task, EventKind::GateFinished { passed })
                };
                self.record(&task.project, result_of_a_stopped_gate, None)?;
                Ok(())
            }
            WorkNews::ProviderPauseWaitedOut { until } => {
                let run = self.run_mut(task)?;
                if run
                    .provider_pause
                    .take_if(|pause| pause.lasts_until(until))
                    .is_none()
                {
                    return Ok(());
                }
                self.record_what_follows_from_the_journal(task)
            }
            WorkNews::FromSession { session, event } => {
                self.take_session_event(task, session, event)
            }
        }
    }

    fn take_prepared_copy(
        &mut self,
        task: &TaskAddress,
        preparation: CopyPreparation,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        if !matches!(run.work, Some(Work::PreparingCopy(_))) {
            return Ok(());
        }
        run.work = None;
        if let Some(ShownCopy {
            directory,
            branch,
            base,
        }) = preparation.copy_new_to_the_journal
        {
            let copy_created = self.occurrence_of_task(
                task,
                EventKind::CopyCreated {
                    directory,
                    branch,
                    base,
                },
            )?;
            self.record(&task.project, copy_created, None)?;
        }
        let (exit_code, timed_out, output) = match preparation.setup {
            Ok(outcome) => (
                outcome.exit_code(),
                outcome.timed_out(),
                outcome.output().to_owned(),
            ),
            Err(failure) => (None, false, failure),
        };
        self.handle(
            task,
            TaskCommand::RecordCopyScript {
                script: CopyScript::Setup,
                exit_code,
                timed_out,
            },
            Some(output.as_bytes()),
        )?;
        Ok(())
    }

    fn take_engagement(
        &mut self,
        task: &TaskAddress,
        serial: u64,
        engagement: SessionEngagement,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let (role, commands, thread_of_the_session) = match run.work.take() {
            Some(Work::OpeningSession {
                serial: awaited_serial,
                opening,
                commands,
                thread_of_the_session,
            }) if awaited_serial == serial => (opening.role, commands, thread_of_the_session),
            other_work => {
                run.work = other_work;
                return Ok(());
            }
        };
        let SessionEngagement {
            rejections,
            engaged,
        } = engagement;
        for rejection in &rejections {
            self.record_draft(task, &role, None, rejection.draft())?;
        }
        match engaged {
            Err(reason) => {
                self.handle(
                    task,
                    TaskCommand::RecordEngagementFailed { role, reason },
                    Some(reasons_by_agent(&rejections).as_bytes()),
                )?;
                Ok(())
            }
            Ok(EngagedSession::KeptFromTheEarlierStep { agent }) => {
                let Some(session_of_that_agent) = self
                    .run(task)?
                    .session
                    .as_ref()
                    .filter(|session| session.agent == agent.name())
                    .map(|session| session.session.clone())
                else {
                    return Ok(());
                };
                self.handle(
                    task,
                    TaskCommand::RecordSessionOpened {
                        role,
                        agent: agent.name().to_owned(),
                        model: agent.model().map(str::to_owned),
                        session: session_of_that_agent,
                    },
                    None,
                )?;
                Ok(())
            }
            Ok(EngagedSession::Opened {
                agent,
                session,
                opening_drafts,
                continues_an_earlier_conversation,
            }) => {
                let opened_session = AgentSession::opened(
                    serial,
                    &agent,
                    session.clone(),
                    continues_an_earlier_conversation,
                    commands,
                    thread_of_the_session,
                );
                for draft in opening_drafts {
                    self.record_draft(task, &role, Some(&opened_session), draft)?;
                }
                self.run_mut(task)?.session = Some(opened_session);
                self.handle(
                    task,
                    TaskCommand::RecordSessionOpened {
                        role,
                        agent: agent.name().to_owned(),
                        model: agent.model().map(str::to_owned),
                        session,
                    },
                    None,
                )?;
                Ok(())
            }
        }
    }

    fn start_turn_from_its_checkpoint(
        &mut self,
        task: &TaskAddress,
        turn: u64,
        changes_of_the_copy: Result<Option<String>, String>,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let (output_tail_lines, limits) = match run.work {
            Some(Work::SavingCheckpoint {
                turn: awaited_turn,
                output_tail_lines,
                limits,
            }) if awaited_turn == turn => (output_tail_lines, limits),
            _ => return Ok(()),
        };
        run.work = None;
        let changes_of_the_copy =
            changes_of_the_copy.map_err(|failure| DaemonError::CheckpointNotSaved {
                task: task.clone(),
                turn,
                failure,
            })?;
        let Some(Effect::StartTurn {
            turn: due_turn,
            prompt,
            ..
        }) = run.state.pending_effects().into_iter().next()
        else {
            return Ok(());
        };
        if due_turn != turn {
            return Ok(());
        }
        let checkpoint_saved = Occurrence {
            turn: Some(turn),
            ..self.occurrence_of_task(
                task,
                EventKind::CheckpointSaved {
                    reference: Checkpoint::BeforeTurn { turn }.reference(task.task),
                },
            )?
        };
        self.record(&task.project, checkpoint_saved, None)?;
        let journal = self.journal(&task.project)?;
        let mut text = prompt.render(|body| journal.read_body(body), output_tail_lines)?;
        let run = self.run(task)?;
        if run
            .session
            .as_ref()
            .is_some_and(|session| session.briefing_is_due)
        {
            let mut summaries_of_passed_steps = Vec::new();
            for passed_step in run.history.passed_steps() {
                let summary = passed_step
                    .summary
                    .as_ref()
                    .map(|summary| journal.read_body(summary))
                    .transpose()?
                    .map(|summary| String::from_utf8_lossy(&summary).into_owned());
                summaries_of_passed_steps.push((passed_step.step.clone(), summary));
            }
            let briefing = SessionBriefing {
                summaries_of_passed_steps,
                changes_of_the_copy: changes_of_the_copy.unwrap_or_default(),
            };
            if let Some(briefing_text) = briefing.text() {
                text = format!("{briefing_text}\n\n{text}");
            }
        }
        let run = self.run_mut(task)?;
        let Some(session) = &mut run.session else {
            return Ok(());
        };
        let its_end_is_already_reported =
            !session.is_reached(SessionCommand::Prompt { turn, text, limits });
        if its_end_is_already_reported {
            return Ok(());
        }
        session.briefing_is_due = false;
        session.open_turn = Some(turn);
        session.has_taken_a_turn = true;
        self.handle(task, TaskCommand::RecordTurnStarted { turn }, None)?;
        Ok(())
    }

    fn take_session_event(
        &mut self,
        task: &TaskAddress,
        serial: u64,
        event: SessionEvent,
    ) -> Result<(), DaemonError> {
        let run = self.run_mut(task)?;
        let Some(session) = run
            .session
            .as_mut()
            .filter(|session| session.serial == serial)
        else {
            return Ok(());
        };
        match event {
            SessionEvent::Draft(draft) => {
                let EventDraft {
                    occurrence: drafted,
                    body,
                    came_late,
                } = *draft;
                let occurrence = if came_late {
                    Occurrence {
                        task: Some(task.task),
                        ..drafted
                    }
                } else {
                    let Some(role) = run.state.current_step().map(|step| step.role.clone()) else {
                        return Ok(());
                    };
                    stamped(task, run, &role, run.session.as_ref(), drafted)
                };
                self.record(
                    &task.project,
                    occurrence,
                    body.as_deref().map(str::as_bytes),
                )?;
                self.record_what_follows_from_the_journal(task)
            }
            SessionEvent::ToolsConnected => {
                self.handle(task, TaskCommand::RecordToolsConnected, None)?;
                Ok(())
            }
            SessionEvent::ToolCalled { turn, call } => self.take_tool_call(task, turn, call),
            SessionEvent::PermissionRequested { turn, request } => {
                self.handle(task, TaskCommand::RequestPermission { turn, request }, None)?;
                Ok(())
            }
            SessionEvent::TurnTimedOut { turn } => {
                self.handle(task, TaskCommand::RecordTurnTimedOut { turn }, None)?;
                Ok(())
            }
            SessionEvent::TurnEnded {
                turn,
                stop_reason,
                usage,
            } => {
                if session.open_turn == Some(turn) {
                    session.open_turn = None;
                }
                self.handle(
                    task,
                    TaskCommand::RecordTurnEnded {
                        turn,
                        stop_reason,
                        usage,
                    },
                    None,
                )?;
                Ok(())
            }
            SessionEvent::TurnFailed {
                turn,
                failure,
                provider_failure,
            } => {
                run.session = None;
                self.record_failed_turn(task, turn, provider_failure, &failure)
            }
            SessionEvent::Closed { reason } => {
                let turn_cut_short = session.open_turn;
                let ended_before_its_first_turn = !session.has_taken_a_turn
                    && matches!(run.work, Some(Work::SavingCheckpoint { .. }));
                let agent = session.agent.clone();
                run.session = None;
                match turn_cut_short {
                    Some(turn) => self.record_failed_turn(task, turn, None, &reason),
                    None if ended_before_its_first_turn => {
                        self.record_lost_engagement(task, &agent, &reason)
                    }
                    None => Ok(()),
                }
            }
        }
    }

    fn take_tool_call(
        &mut self,
        task: &TaskAddress,
        turn: u64,
        call: HarnessToolCall,
    ) -> Result<(), DaemonError> {
        match call {
            HarnessToolCall::StepDone { summary } => {
                let run = self.run(task)?;
                let Some(role) = run.state.current_step().map(|step| step.role.clone()) else {
                    return Ok(());
                };
                let step_done = stamped(
                    task,
                    run,
                    &role,
                    run.session.as_ref(),
                    Occurrence {
                        turn: Some(turn),
                        ..Occurrence::new(Timestamp::now(), EventKind::ToolStepDone)
                    },
                );
                self.record(&task.project, step_done, Some(summary.as_bytes()))?;
                self.handle(
                    task,
                    TaskCommand::SignalReady(ReadySignal::FromAgent { turn }),
                    None,
                )?;
            }
            HarnessToolCall::Ask {
                question,
                confidence,
            } => {
                let confidence_of_the_agent =
                    confidence.map(|confidence| json!({ "confidence": confidence }).to_string());
                self.handle(
                    task,
                    TaskCommand::AskHuman { turn, question },
                    confidence_of_the_agent.as_deref().map(str::as_bytes),
                )?;
            }
            HarnessToolCall::Blocked { reason } => {
                self.handle(task, TaskCommand::ReportBlocked { turn, reason }, None)?;
            }
        }
        Ok(())
    }

    fn record_failed_turn(
        &mut self,
        task: &TaskAddress,
        turn: u64,
        provider_failure: Option<ProviderFailure>,
        failure: &str,
    ) -> Result<(), DaemonError> {
        let candidates = match provider_failure {
            Some(ProviderFailure::ProviderUnavailable) => self.agents_that_can_take_the_step(task),
            Some(ProviderFailure::SignInRequired) | None => Ok(Vec::new()),
        };
        self.handle(
            task,
            interruption_of_turn(
                turn,
                provider_failure,
                candidates.as_deref().unwrap_or_default().to_vec(),
            ),
            Some(failure.as_bytes()),
        )?;
        candidates?;
        Ok(())
    }

    fn agents_that_can_take_the_step(
        &self,
        task: &TaskAddress,
    ) -> Result<Vec<String>, DaemonError> {
        let run = self.run(task)?;
        let Some(opening) = run.state.session_opening() else {
            return Ok(Vec::new());
        };
        let project_settings = self.project_settings(&task.project)?;
        let Ok(candidates) = AgentRouter::new(project_settings.roles())
            .candidates(&opening.role, &casting_of(&opening, run))
        else {
            return Ok(Vec::new());
        };
        Ok(candidates
            .into_iter()
            .filter(|candidate| matches!(candidate, AgentDescription::Acp(_)))
            .map(|candidate| candidate.name().to_owned())
            .collect())
    }

    fn record_lost_engagement(
        &mut self,
        task: &TaskAddress,
        agent: &str,
        failure: &str,
    ) -> Result<(), DaemonError> {
        let Some(role) = self
            .run(task)?
            .state
            .current_step()
            .map(|step| step.role.clone())
        else {
            return Ok(());
        };
        self.handle(
            task,
            TaskCommand::RecordEngagementFailed {
                role,
                reason: format!("agent `{agent}` ended before its first turn"),
            },
            Some(failure.as_bytes()),
        )?;
        Ok(())
    }

    fn record_draft(
        &mut self,
        task: &TaskAddress,
        role: &str,
        session: Option<&AgentSession>,
        draft: EventDraft,
    ) -> Result<(), DaemonError> {
        let occurrence = stamped(task, self.run(task)?, role, session, draft.occurrence);
        self.record(
            &task.project,
            occurrence,
            draft.body.as_deref().map(str::as_bytes),
        )?;
        Ok(())
    }
}

fn casting_of(opening: &SessionOpening, run: &TaskRun) -> Casting {
    Casting {
        agent_of_the_step: opening.agent_of_the_step.clone(),
        refused_agents: opening.refused_agents.clone(),
        agents_of_roles: run.history.agents_of_roles().clone(),
    }
}

fn interruption_of_turn(
    turn: u64,
    provider_failure: Option<ProviderFailure>,
    candidates: Vec<String>,
) -> TaskCommand {
    TaskCommand::RecordTurnInterrupted {
        turn,
        provider_failure,
        candidates,
    }
}

fn stamped(
    task: &TaskAddress,
    run: &TaskRun,
    role: &str,
    session: Option<&AgentSession>,
    drafted: Occurrence,
) -> Occurrence {
    Occurrence {
        task: Some(task.task),
        step: run.state.current_step().map(|step| step.id.clone()),
        role: Some(role.to_owned()),
        agent: drafted
            .agent
            .or_else(|| session.map(|session| session.agent.clone())),
        model: drafted
            .model
            .or_else(|| session.and_then(|session| session.model.clone())),
        ..drafted
    }
}

fn occurrence_that_came_late(task: &TaskAddress, kind: EventKind) -> Occurrence {
    Occurrence {
        task: Some(task.task),
        ..Occurrence::new(Timestamp::now(), kind)
    }
}

fn limits_of_a_session(project_settings: &ProjectSettings) -> SessionLimits {
    SessionLimits {
        opening: LONGEST_OPENING_OF_A_SESSION,
        turn: project_settings.turn_timeout(),
        silence: project_settings.idle_timeout(),
        answer_to_cancel: LONGEST_ANSWER_TO_A_CANCEL,
    }
}

fn directory_of_the_copy(task: &TaskAddress, run: &TaskRun) -> Result<PathBuf, DaemonError> {
    match run.history.copy() {
        Some(copy) => Ok(Path::new(&copy.directory).to_owned()),
        None => Err(DaemonError::NoWorkingCopy { task: task.clone() }),
    }
}

fn copy_of_task(copies: &ProjectCopies, task: u64) -> Result<artel_worktree::TaskCopy, CopyError> {
    copies
        .of_task(task)?
        .ok_or(CopyError::NoCopyOfTask { task })
}
