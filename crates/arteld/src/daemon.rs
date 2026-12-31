mod branch_check;
mod branch_sync;
mod clean_stop;
mod command_lists;
mod copy_terms;
mod dialogue_operations;
mod files_question;
mod journal_question;
mod lost_keepers;
mod operator_refusals;
mod processes_question;
mod readiness_operations;
mod start_of_work;
mod step_check;
mod step_plans;
mod task_execution;
mod task_operations;
mod task_reopening;
mod task_restore;
mod unfinished_work;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use artel_agents::harness_tools::HarnessToolsSetup;
use artel_agents::{KeeperCommand, LaunchedProcesses, LostKeepers, ToolServer};
use artel_core::daemon_record::DaemonRecord;
use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::journal::{Journal, JournalError};
use artel_core::private_directory::create_private_directory;
use artel_core::settings::{AgentDescription, SharedConfig, SharedSettings};
use artel_core::task::{ReadySignal, TaskCommand};
use artel_proto::{
    AgentReach, BodyReference, DaemonFrame, DaemonGreeting, Event, EventKind, EventsSubscribe,
    Hello, ListedAgent, ListedProject, Occurrence, Operation, PROTOCOL_VERSION, ProjectAdd,
    ReadinessCancellation, Request, Response, ResponseError, StepLeave, Subscription, TaskAddress,
};
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use crate::capabilities_of_agents::CapabilitiesOfAgents;
use crate::connected_client::ConnectedClient;
use crate::connection::Connection;
use crate::copy_term_watch::CopyTermWatch;
use crate::daemon_error::DaemonError;
use crate::daemon_lock::DaemonLock;
use crate::earlier_daemon::EarlierDaemon;
use crate::feed_scope::FeedScope;
use crate::hidden_command::HiddenCommand;
use crate::keepers_of_the_earlier_daemon::KeepersOfTheEarlierDaemon;
use crate::led_readiness_check::LedReadinessCheck;
use crate::lowered_priority::LoweredPriority;
use crate::names_of_unknown_processes::names_of_the_unknown;
use crate::open_files_question::OpenFilesQuestion;
use crate::open_journal_question::OpenJournalQuestion;
use crate::open_processes_question::OpenProcessesQuestion;
use crate::operator_socket::OperatorSocket;
use crate::processes_of_the_earlier_daemon::ProcessesOfTheEarlierDaemon;
use crate::project_repository::ProjectRepository;
use crate::readiness_history::ReadinessHistory;
use crate::readiness_progress::ReadinessProgress;
use crate::settings_at_the_start::{SettingsAtTheStart, SettingsOnTheDisk};
use crate::settings_history::SettingsHistory;
use crate::shared_config_file::SharedConfigFile;
use crate::task_run::TaskRun;
use crate::work_report::{WorkNews, WorkReport};

const NAME_OF_THE_TOOL_SERVER: &str = "artel";

pub struct Daemon {
    home_directory: PathBuf,
    shared_config: SharedConfig,
    settings: SharedSettings,
    data_directory: DataDirectory,
    daemon_record: DaemonRecord,
    accepted_files: AcceptedFiles,
    files_question: Option<OpenFilesQuestion>,
    processes_question: Option<OpenProcessesQuestion>,
    at_work_since_the_last_look: BTreeSet<String>,
    next_look_at_the_files: Instant,
    journals: BTreeMap<String, Journal>,
    capabilities_of_agents: CapabilitiesOfAgents,
    connections: BTreeMap<u64, Connection>,
    launched_processes: LaunchedProcesses,
    tasks: BTreeMap<TaskAddress, TaskRun>,
    copy_term_watch: CopyTermWatch,
    settings_histories: BTreeMap<String, SettingsHistory>,
    journal_questions: BTreeMap<String, OpenJournalQuestion>,
    readiness: BTreeMap<String, ReadinessHistory>,
    running_readiness_checks: BTreeMap<String, LedReadinessCheck>,
    reports: UnboundedSender<WorkReport>,
    readiness_progress: UnboundedSender<ReadinessProgress>,
    own_program: PathBuf,
    last_session_serial: u64,
    last_command_list_serial: u64,
    _lock: DaemonLock,
}

struct OpenedSettings {
    shared_config: SharedConfig,
    settings: SharedSettings,
    new_projects: Vec<NewProject>,
}

struct NewProject {
    name: String,
    events_written_earlier: Vec<Event>,
    begun_journal: Option<Journal>,
}

struct Answer {
    result: Value,
    events_after_the_answer: Vec<Event>,
}

impl Answer {
    fn of(result: impl Serialize) -> Result<Self, ResponseError> {
        Ok(Self {
            result: serde_json::to_value(result)
                .map_err(|source| ResponseError::internal_error(source.to_string()))?,
            events_after_the_answer: Vec::new(),
        })
    }
}

impl Daemon {
    pub fn start(
        config_directory: &Path,
        home_directory: &Path,
        lowered_priority: &LoweredPriority,
        reports: UnboundedSender<WorkReport>,
        readiness_progress: UnboundedSender<ReadinessProgress>,
    ) -> Result<Self, DaemonError> {
        let shared_config = SharedConfig::on_the_disk(config_directory);
        let settings = SharedSettings::of(&shared_config, home_directory)?;
        let mut daemon_record = DaemonRecord::read(config_directory, home_directory)?;
        refuse_another_data_directory(&settings, &daemon_record)?;
        let data_directory_to_serve = DataDirectory::at(settings.data_directory());
        OperatorSocket::refuse_a_path_that_does_not_fit(
            &data_directory_to_serve.operator_socket(),
        )?;
        OperatorSocket::refuse_a_path_that_does_not_fit(&tool_socket_of_session(
            &data_directory_to_serve,
            u64::MAX,
        ))?;
        let own_program =
            std::env::current_exe().map_err(|source| DaemonError::OwnProgramUnknown { source })?;
        let data_directory = DataDirectory::initialize(settings.data_directory())?;
        let lock = lock_of_the_only_daemon(&data_directory)?;
        let niceness_threshold_was_on_record = daemon_record.niceness_threshold().is_some();
        let niceness_threshold =
            daemon_record.keep_the_least_niceness_threshold(lowered_priority.niceness)?;
        let keepers_of_the_earlier_daemon = KeepersOfTheEarlierDaemon::ended_by_their_notes(
            &daemon_record.keeper_notes(),
            niceness_threshold,
        )?;
        create_open_to_the_owner_only(&data_directory.tools_directory())?;
        let mut journals = opened_journals(
            data_directory.projects_with_a_journal()?,
            &data_directory,
            &daemon_record,
        )?;
        let events_of_the_earlier_daemon = journals
            .iter()
            .map(|(project, journal)| Ok((project.clone(), journal.read_after(0)?)))
            .collect::<Result<BTreeMap<_, _>, DaemonError>>()?;
        for events in events_of_the_earlier_daemon.values() {
            OpenJournalQuestion::of(events).end_the_survivors_of_a_cleanup_cut_short();
            ProcessesOfTheEarlierDaemon::recorded_in(events).end_those_that_still_run();
        }
        let launched_processes = LaunchedProcesses::with_the_niceness_threshold(niceness_threshold);
        let an_earlier_daemon_worked_here =
            niceness_threshold_was_on_record || !events_of_the_earlier_daemon.is_empty();
        if an_earlier_daemon_worked_here {
            launched_processes.go_on_after_an_earlier_daemon();
        }
        let unknown_processes = names_of_the_unknown(&launched_processes.left_processes());
        let earlier_daemon = EarlierDaemon::recorded_in(
            &events_of_the_earlier_daemon,
            daemon_record.accepted_settings(),
            projects_without_a_journal(&settings, &journals),
            keepers_of_the_earlier_daemon.agents,
            unknown_processes.clone(),
        );
        let settings_on_the_disk = SettingsOnTheDisk {
            shared_config,
            settings,
            data_directory: &data_directory,
            home_directory,
        };
        let SettingsAtTheStart {
            shared_config,
            settings,
            accepted_files,
            files_question,
            events: events_about_the_settings,
        } = settings_on_the_disk.compared_with_the_accepted_by(earlier_daemon)?;
        journals.extend(opened_journals(
            projects_without_a_journal(&settings, &journals),
            &data_directory,
            &daemon_record,
        )?);
        daemon_record.keep_the_data_directory(data_directory.root())?;
        let mut daemon = Self {
            home_directory: home_directory.to_owned(),
            shared_config,
            accepted_files,
            files_question,
            processes_question: None,
            at_work_since_the_last_look: unknown_processes.clone(),
            next_look_at_the_files: Instant::now(),
            data_directory,
            daemon_record,
            journals,
            capabilities_of_agents: CapabilitiesOfAgents::default(),
            connections: BTreeMap::new(),
            launched_processes,
            tasks: BTreeMap::new(),
            copy_term_watch: CopyTermWatch::default(),
            settings_histories: BTreeMap::new(),
            journal_questions: BTreeMap::new(),
            readiness: BTreeMap::new(),
            running_readiness_checks: BTreeMap::new(),
            reports,
            readiness_progress,
            own_program,
            last_session_serial: 0,
            last_command_list_serial: 0,
            settings,
            _lock: lock,
        };
        let every_project = daemon.projects_new_in(&daemon.settings)?;
        daemon.take_over(every_project);
        daemon.record_in_every_journal(&EventKind::DaemonStarted { keeps_ledger: true }, None)?;
        daemon.ask_about_the_lost_keepers(
            keepers_of_the_earlier_daemon.lost,
            &events_of_the_earlier_daemon,
        )?;
        daemon.record_the_unknown_processes(unknown_processes)?;
        for event in &events_about_the_settings {
            daemon.record_in_every_journal(event, None)?;
        }
        for note in &keepers_of_the_earlier_daemon.ended {
            daemon.daemon_record.keeper_notes().remove(note)?;
        }
        daemon.keep_the_accepted_shared_config()?;
        if daemon.files_question.is_none() {
            daemon.mark_the_accepted_settings()?;
        }
        daemon.go_on_after_the_earlier_daemon()?;
        Ok(daemon)
    }

    fn go_on_after_the_earlier_daemon(&mut self) -> Result<(), DaemonError> {
        self.cancel_the_readiness_checks_nobody_leads()?;
        self.record_the_copies_replaced_before_the_stop();
        self.record_the_copies_removed_right_before_the_stop();
        self.drive_every_task();
        self.look_at_the_copy_terms();
        Ok(())
    }

    pub fn operator_socket(&self) -> PathBuf {
        self.data_directory.operator_socket()
    }

    fn harness_tools_of_session(
        &self,
        session_serial: u64,
    ) -> Result<HarnessToolsSetup, DaemonError> {
        let socket = tool_socket_of_session(&self.data_directory, session_serial);
        let Some(socket_as_text) = socket.to_str() else {
            return Err(DaemonError::ToolSocketPathNotUnicode { socket });
        };
        Ok(HarnessToolsSetup {
            bridge: ToolServer {
                name: NAME_OF_THE_TOOL_SERVER.to_owned(),
                program: self.own_program.clone(),
                arguments: HiddenCommand::arguments_of_harness_tools(socket_as_text),
            },
            socket,
        })
    }

    fn keeper_of_an_agent(&self) -> KeeperCommand {
        let reports = self.reports.clone();
        KeeperCommand {
            program: self.own_program.clone(),
            arguments: HiddenCommand::arguments_before_the_agent_to_keep(),
            notes: self.daemon_record.keeper_notes(),
            lost_keepers: LostKeepers::told_to(move |note| {
                let _daemon_may_be_stopping = reports.send(WorkReport {
                    task: note.task.clone(),
                    news: WorkNews::KeeperLost(note),
                });
            }),
        }
    }

    pub fn open_connection(
        &mut self,
        connection: u64,
        pid_of_the_client: Option<u32>,
        lines_to_the_client: UnboundedSender<String>,
    ) {
        let client = pid_of_the_client
            .map_or_else(ConnectedClient::that_nobody_can_identify, |pid| {
                ConnectedClient::with_origin(pid, self.launched_processes.origin_of(pid))
            });
        self.connections
            .insert(connection, Connection::new(lines_to_the_client, client));
    }

    pub fn close_connection(&mut self, connection: u64) {
        self.connections.remove(&connection);
    }

    pub fn receive_line(&mut self, connection: u64, line: &str) {
        let (response, events_after_the_answer) = match Request::from_line(line) {
            Err(refusal) => (refusal, Vec::new()),
            Ok(request) => match self.perform(connection, request.operation) {
                Ok(answer) => (
                    Response::success(request.id, answer.result),
                    answer.events_after_the_answer,
                ),
                Err(refusal) => (Response::failure(Some(request.id), refusal), Vec::new()),
            },
        };
        let mut frames = vec![DaemonFrame::Response(response)];
        frames.extend(
            events_after_the_answer
                .into_iter()
                .map(|event| DaemonFrame::Event(Box::new(event))),
        );
        let Some(asking_connection) = self.connections.get(&connection) else {
            return;
        };
        for frame in frames {
            match frame.to_line() {
                Ok(frame_line) => asking_connection.send_line(frame_line),
                Err(source) => {
                    eprintln!("arteld: {}", DaemonError::UnwritableFrame { source });
                    return;
                }
            }
        }
    }

    fn perform(&mut self, connection: u64, operation: Operation) -> Result<Answer, ResponseError> {
        if !matches!(operation, Operation::Hello(_)) {
            self.refuse_everyone_but_the_human(connection, &operation)?;
            if !self.connection(connection)?.greeted {
                return Err(ResponseError::refused(format!(
                    "`{}` came before `hello`: the protocol versions are not compared yet",
                    operation.method()
                )));
            }
            if self.take_in_the_changes_of_the_settings()? {
                self.drive_every_task();
            }
        }
        match operation {
            Operation::Hello(hello) => self.greet(connection, &hello),
            Operation::ProjectAdd(project_add) => self.add_project(project_add),
            Operation::ProjectList => Answer::of(self.listed_projects()),
            Operation::ProjectCheck(checked_project) => self.check_project(checked_project),
            Operation::ProjectCheckStop(checked_project) => {
                self.stop_project_check(&checked_project)
            }
            Operation::ProjectReadiness(checked_project) => self.show_readiness(&checked_project),
            Operation::AgentList => Answer::of(self.listed_agents()),
            Operation::EventsSubscribe(events_subscribe) => {
                self.subscribe(connection, events_subscribe)
            }
            Operation::TaskCreate(task_create) => self.create_task(task_create),
            Operation::TaskReopen(task_reopen) => self.reopen_task(task_reopen),
            Operation::TaskList(task_list) => self.list_tasks(&task_list),
            Operation::TaskShow(task) => self.show_task(&task),
            Operation::TaskStop(task) => self.command_of_the_human(&task, TaskCommand::Stop),
            Operation::TaskAbandon(task) => self.command_of_the_human(&task, TaskCommand::Abandon),
            Operation::TaskSignalReady(task) => {
                self.command_of_the_human(&task, TaskCommand::SignalReady(ReadySignal::FromHuman))
            }
            Operation::TaskSkipStep(task) => {
                self.command_of_the_human(&task, TaskCommand::LeaveStep(StepLeave::Skip))
            }
            Operation::TaskReturnToStep(task_return_to_step) => {
                self.return_to_step(task_return_to_step)
            }
            Operation::TaskPause(task) => self.command_of_the_human(&task, TaskCommand::Pause),
            Operation::TaskResume(task) => self.command_of_the_human(&task, TaskCommand::Resume),
            Operation::TaskSteps(task) => self.print_steps(&task),
            Operation::TaskChangeSteps(task_change_steps) => self.change_steps(task_change_steps),
            Operation::TaskRestore(task_restore) => self.restore_task(&task_restore),
            Operation::SessionSend(session_send) => self.send_message(session_send),
            Operation::SessionSetMode(session_set_mode) => self.switch_mode(&session_set_mode),
            Operation::QueueList(task) => self.list_queue(&task),
            Operation::QueueEdit(queue_edit) => self.edit_message(queue_edit),
            Operation::QueueRemove(queue_remove) => self.remove_message(&queue_remove),
            Operation::AttentionList => self.list_attention(),
            Operation::AttentionAnswer(attention_answer) => self.answer_attention(attention_answer),
            Operation::ReviewRemark(review_remark) => self.add_remark(review_remark),
            Operation::ReviewApprove(task) => {
                self.command_of_the_human(&task, TaskCommand::ApproveStep)
            }
            Operation::ReviewReject(task) => {
                self.command_of_the_human(&task, TaskCommand::RejectStep)
            }
            Operation::StatsGates(stats_gates) => self.gate_statistics(&stats_gates),
            Operation::WorktreeList(worktree_list) => self.list_copies(&worktree_list),
            Operation::WorktreeRemove(worktree_remove) => self.remove_copy(&worktree_remove),
        }
    }

    fn greet(&mut self, connection: u64, hello: &Hello) -> Result<Answer, ResponseError> {
        if hello.protocol_version != PROTOCOL_VERSION {
            return Err(ResponseError::refused(format!(
                "the client speaks protocol version {}, this arteld speaks version {PROTOCOL_VERSION}",
                hello.protocol_version
            )));
        }
        self.connection_mut(connection)?.greeted = true;
        Answer::of(DaemonGreeting {
            protocol_version: PROTOCOL_VERSION,
        })
    }

    fn add_project(&mut self, project_add: ProjectAdd) -> Result<Answer, ResponseError> {
        let ProjectAdd { name, path } = project_add;
        if self.settings.project(&name).is_some() {
            return Err(ResponseError::refused(format!(
                "project `{name}` is already registered"
            )));
        }
        self.data_directory
            .project_directory(&name)
            .map_err(DaemonError::from)?;
        let repository = ProjectRepository::at(&path)?;
        if let Some(registered) = self
            .settings
            .projects()
            .find(|registered| repository.is_at(registered.path()))
        {
            return Err(ResponseError::refused(format!(
                "{} is already registered as project `{}`",
                repository.root_as_text(),
                registered.name()
            )));
        }
        self.refuse_to_write_over_a_change_of_the_shared_config()?;
        let written_config = SharedConfigFile::holding(&self.shared_config)
            .register_project(&name, repository.root_as_text())?;
        let opened_settings = self.open_the_settings_of(written_config)?;
        self.serve(opened_settings);
        self.record_kind(
            &name,
            EventKind::ProjectRegistered {
                path: repository.root_as_text().to_owned(),
            },
        )?;
        self.record_in_every_journal(
            &EventKind::SettingsChanged {
                shared_config_sha256: self.shared_config.sha256(),
                accepted_files_sha256: Some(self.accepted_files.sha256()),
            },
            None,
        )?;
        self.keep_the_accepted_shared_config()?;
        self.mark_the_accepted_settings()?;
        self.cancel_the_readiness_checks_nobody_leads()?;
        self.drive_every_task();
        Answer::of(ListedProject {
            name,
            path: repository.root().to_owned(),
        })
    }

    fn listed_projects(&self) -> Vec<ListedProject> {
        self.settings
            .projects()
            .map(|registered| ListedProject {
                name: registered.name().to_owned(),
                path: registered.path().to_owned(),
            })
            .collect()
    }

    fn listed_agents(&self) -> Vec<ListedAgent> {
        self.settings
            .agents()
            .map(|description| {
                let (model, reach) = match description {
                    AgentDescription::Acp(acp_agent) => (
                        acp_agent.model(),
                        AgentReach::Acp {
                            command: std::iter::once(acp_agent.program().to_owned())
                                .chain(acp_agent.arguments().iter().cloned())
                                .collect(),
                            env: acp_agent.environment_variables().to_vec(),
                        },
                    ),
                    AgentDescription::Model(model_agent) => (
                        model_agent.model(),
                        AgentReach::Model {
                            endpoint: model_agent.endpoint().to_owned(),
                            key_env: model_agent.key_variable().map(str::to_owned),
                        },
                    ),
                };
                ListedAgent {
                    name: description.name().to_owned(),
                    model: model.map(str::to_owned),
                    reach,
                    capabilities: self
                        .capabilities_of_agents
                        .of_agent(description.name())
                        .cloned(),
                }
            })
            .collect()
    }

    fn subscribe(
        &mut self,
        connection: u64,
        events_subscribe: EventsSubscribe,
    ) -> Result<Answer, ResponseError> {
        let EventsSubscribe {
            only_project,
            last_seen_sequence_numbers,
        } = events_subscribe;
        if self.connection(connection)?.feed_scope.is_some() {
            return Err(ResponseError::refused(
                "this connection already has a subscription",
            ));
        }
        let feed_scope = FeedScope::of(only_project);
        for project in last_seen_sequence_numbers.keys() {
            if !feed_scope.covers(project) {
                return Err(ResponseError::refused(format!(
                    "a position in the journal of project `{project}` is given, but the subscription leaves that project out"
                )));
            }
        }
        if let FeedScope::OnlyProject(project) = &feed_scope {
            self.journal(project)?;
        }
        for project in last_seen_sequence_numbers.keys() {
            self.journal(project)?;
        }
        let mut journal_ends = BTreeMap::new();
        let mut unseen_events = Vec::new();
        for (project, journal) in self.journals_of_registered_projects() {
            if !feed_scope.covers(project) {
                continue;
            }
            let last_seen = last_seen_sequence_numbers
                .get(project)
                .copied()
                .unwrap_or(0);
            let journal_end = journal.last_sequence_number();
            if last_seen > journal_end {
                return Err(ResponseError::refused(format!(
                    "the journal of project `{project}` ends at event {journal_end}, position {last_seen} lies after it"
                )));
            }
            unseen_events.extend(journal.read_after(last_seen).map_err(DaemonError::from)?);
            journal_ends.insert(project.clone(), journal_end);
        }
        self.connection_mut(connection)?.feed_scope = Some(feed_scope);
        Ok(Answer {
            events_after_the_answer: unseen_events,
            ..Answer::of(Subscription { journal_ends })?
        })
    }

    fn open_the_settings_of(
        &self,
        shared_config: SharedConfig,
    ) -> Result<OpenedSettings, DaemonError> {
        let settings = SharedSettings::of(&shared_config, &self.home_directory)?;
        if settings.data_directory() != self.data_directory.root() {
            return Err(DaemonError::DataDirectoryMoved {
                configured: settings.data_directory().to_owned(),
                served: self.data_directory.root().to_owned(),
            });
        }
        Ok(OpenedSettings {
            new_projects: self.projects_new_in(&settings)?,
            shared_config,
            settings,
        })
    }

    fn serve(&mut self, opened_settings: OpenedSettings) {
        let OpenedSettings {
            shared_config,
            settings,
            new_projects,
        } = opened_settings;
        self.shared_config = shared_config;
        self.settings = settings;
        self.take_over(new_projects);
        let settings = &self.settings;
        self.tasks
            .retain(|task, _| settings.project(&task.project).is_some());
        self.settings_histories
            .retain(|project, _| settings.project(project).is_some());
        self.journal_questions
            .retain(|project, _| settings.project(project).is_some());
        self.readiness
            .retain(|project, _| settings.project(project).is_some());
        for (project, check) in &self.running_readiness_checks {
            if settings.project(project).is_none() {
                check.cancel(ReadinessCancellation::LeftByTheDaemon);
            }
        }
    }

    fn projects_new_in(&self, settings: &SharedSettings) -> Result<Vec<NewProject>, DaemonError> {
        let mut new_projects = Vec::new();
        for registered in settings.projects() {
            let name = registered.name();
            if self.settings_histories.contains_key(name) {
                continue;
            }
            new_projects.push(if let Some(journal) = self.journals.get(name) {
                NewProject {
                    name: name.to_owned(),
                    events_written_earlier: journal.read_after(0)?,
                    begun_journal: None,
                }
            } else {
                let begun_journal = self.begun_journal_of(name)?;
                NewProject {
                    name: name.to_owned(),
                    events_written_earlier: begun_journal.read_after(0)?,
                    begun_journal: Some(begun_journal),
                }
            });
        }
        Ok(new_projects)
    }

    fn begun_journal_of(&self, project: &str) -> Result<Journal, DaemonError> {
        let project_directory = self.data_directory.project_directory(project)?;
        Ok(Journal::begin(
            &project_directory,
            &self.daemon_record,
            Timestamp::now(),
        )?)
    }

    fn take_over(&mut self, new_projects: Vec<NewProject>) {
        for new_project in new_projects {
            let NewProject {
                name: project,
                events_written_earlier,
                begun_journal,
            } = new_project;
            for event in &events_written_earlier {
                self.capabilities_of_agents.learn_from(event);
                if let (EventKind::TaskCreated { .. }, Some(task)) =
                    (&event.occurrence.kind, event.occurrence.task)
                    && let Some(run) = TaskRun::folded(task, &events_written_earlier)
                {
                    let address = TaskAddress {
                        project: project.clone(),
                        task,
                    };
                    self.tasks.insert(address, run);
                }
            }
            self.settings_histories.insert(
                project.clone(),
                SettingsHistory::of(&events_written_earlier),
            );
            self.journal_questions.insert(
                project.clone(),
                OpenJournalQuestion::of(&events_written_earlier),
            );
            self.readiness.insert(
                project.clone(),
                ReadinessHistory::of(&events_written_earlier),
            );
            if let Some(begun_journal) = begun_journal {
                self.journals.insert(project, begun_journal);
            }
        }
    }

    fn record_in_every_journal(
        &mut self,
        kind: &EventKind,
        body: Option<&[u8]>,
    ) -> Result<(), DaemonError> {
        let projects: Vec<String> = self.journals.keys().cloned().collect();
        for project in projects {
            let occurrence = Occurrence::new(Timestamp::now(), kind.clone());
            self.record(&project, occurrence, body)?;
        }
        Ok(())
    }

    fn record_kind(&mut self, project: &str, kind: EventKind) -> Result<Event, DaemonError> {
        self.record(project, Occurrence::new(Timestamp::now(), kind), None)
    }

    fn record(
        &mut self,
        project: &str,
        occurrence: Occurrence,
        body: Option<&[u8]>,
    ) -> Result<Event, DaemonError> {
        let occurrence = Occurrence {
            config_revision: self.accepted_revision(),
            ..occurrence
        };
        let Some(journal) = self.journals.get_mut(project) else {
            return Err(DaemonError::JournalNotOpen {
                project: project.to_owned(),
            });
        };
        let event = match body {
            Some(body) => journal.append_with_body(occurrence, body)?,
            None => journal.append(occurrence)?,
        };
        let mut written_events = journal.take_the_events_about_the_findings();
        written_events.push(event.clone());
        written_events.sort_by_key(|written| written.sequence_number);
        for written in &written_events {
            self.take_in_and_send_out(written)?;
        }
        Ok(event)
    }

    pub fn put_in_order_what_reading_noticed_in_the_journals(&mut self) {
        self.put_the_journals_in_order(Journal::put_in_order_what_reading_noticed);
    }

    fn put_every_day_of_the_journals_in_order(&mut self) {
        self.put_the_journals_in_order(Journal::put_in_order_every_day);
    }

    fn put_the_journals_in_order(
        &mut self,
        put_in_order: fn(&mut Journal, Timestamp) -> Result<(), JournalError>,
    ) {
        let mut written_events = Vec::new();
        for (project, journal) in &mut self.journals {
            if let Err(failure) = put_in_order(journal, Timestamp::now()) {
                eprintln!(
                    "arteld: the journal of project {project} was not put in order: {failure}"
                );
            }
            written_events.extend(journal.take_the_events_about_the_findings());
        }
        for written in &written_events {
            if let Err(failure) = self.take_in_and_send_out(written) {
                eprintln!("arteld: {failure}");
            }
        }
    }

    fn take_in_and_send_out(&mut self, event: &Event) -> Result<(), DaemonError> {
        if self.settings.project(&event.project).is_none() {
            return Ok(());
        }
        self.capabilities_of_agents.learn_from(event);
        for (task, run) in &mut self.tasks {
            if task.project == event.project {
                run.apply(event);
            }
        }
        if let Some(settings_history) = self.settings_histories.get_mut(&event.project) {
            settings_history.apply(event);
        }
        if let Some(journal_question) = self.journal_questions.get_mut(&event.project) {
            journal_question.apply(event);
        }
        if let Some(readiness) = self.readiness.get_mut(&event.project) {
            readiness.apply(event);
        }
        let event_line = DaemonFrame::Event(Box::new(event.clone()))
            .to_line()
            .map_err(|source| DaemonError::UnwritableFrame { source })?;
        for connection in self.connections.values() {
            if connection.follows(&event.project) {
                connection.send_line(event_line.clone());
            }
        }
        Ok(())
    }

    fn text_for_the_human(
        &self,
        project: &str,
        reference: &BodyReference,
    ) -> Result<String, DaemonError> {
        match self.journal(project)?.read_body(reference) {
            Ok(text) => Ok(String::from_utf8_lossy(&text).into_owned()),
            Err(loss @ (JournalError::ForeignText { .. } | JournalError::UnknownText { .. })) => {
                Ok(format!("[{loss}]"))
            }
            Err(failure) => Err(failure.into()),
        }
    }

    fn journals_of_registered_projects(&self) -> impl Iterator<Item = (&String, &Journal)> {
        self.journals
            .iter()
            .filter(|(project, _)| self.settings.project(project).is_some())
    }

    fn journal(&self, project: &str) -> Result<&Journal, DaemonError> {
        self.journals
            .get(project)
            .filter(|_| self.settings.project(project).is_some())
            .ok_or_else(|| DaemonError::UnknownProject {
                project: project.to_owned(),
            })
    }

    fn connection(&self, connection: u64) -> Result<&Connection, ResponseError> {
        self.connections
            .get(&connection)
            .ok_or_else(connection_is_closed)
    }

    fn connection_mut(&mut self, connection: u64) -> Result<&mut Connection, ResponseError> {
        self.connections
            .get_mut(&connection)
            .ok_or_else(connection_is_closed)
    }
}

fn refuse_another_data_directory(
    settings: &SharedSettings,
    daemon_record: &DaemonRecord,
) -> Result<(), DaemonError> {
    match daemon_record.data_directory() {
        Some(kept) if kept != settings.data_directory() => Err(DaemonError::AnotherDataDirectory {
            configured: settings.data_directory().to_owned(),
            kept: kept.to_owned(),
            record: daemon_record.directory().to_owned(),
        }),
        Some(_) | None => Ok(()),
    }
}

fn projects_without_a_journal(
    settings: &SharedSettings,
    journals: &BTreeMap<String, Journal>,
) -> Vec<String> {
    settings
        .projects()
        .map(|registered| registered.name().to_owned())
        .filter(|project| !journals.contains_key(project))
        .collect()
}

fn opened_journals(
    projects: Vec<String>,
    data_directory: &DataDirectory,
    daemon_record: &DaemonRecord,
) -> Result<BTreeMap<String, Journal>, DaemonError> {
    projects
        .into_iter()
        .map(|project| {
            let project_directory = data_directory.project_directory(&project)?;
            let journal = Journal::open(&project_directory, daemon_record, Timestamp::now())?;
            Ok((project, journal))
        })
        .collect()
}

fn lock_of_the_only_daemon(data_directory: &DataDirectory) -> Result<DaemonLock, DaemonError> {
    create_open_to_the_owner_only(&data_directory.run_directory())?;
    DaemonLock::acquire(&data_directory.daemon_lock())
}

fn create_open_to_the_owner_only(directory: &Path) -> Result<(), DaemonError> {
    create_private_directory(directory).map_err(DaemonError::io(directory))
}

fn tool_socket_of_session(data_directory: &DataDirectory, session_serial: u64) -> PathBuf {
    data_directory
        .tools_directory()
        .join(format!("{session_serial}.sock"))
}

fn connection_is_closed() -> ResponseError {
    ResponseError::internal_error("the connection is closed already")
}
