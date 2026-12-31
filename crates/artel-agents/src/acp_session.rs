use std::collections::VecDeque;
use std::future;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::Responder;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, Implementation, InitializeRequest, LoadSessionRequest,
    LoadSessionResponse, McpServer, McpServerStdio, NewSessionRequest, PermissionOptionId,
    PromptRequest, PromptResponse, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SelectedPermissionOutcome, SessionId, SessionModeId,
    SessionModeState, SessionUpdate, SetSessionModeRequest, ToolCallId, ToolCallUpdate,
    ToolCallUpdateFields,
};
use agent_client_protocol::{Error, is_incoming_transport_closed};
use artel_core::attention::PermissionRequest;
use artel_proto::{EventKind, PermissionOption};
use jiff::Timestamp;
use serde_json::Value;

use super::agent_connection::AgentConnection;
use super::end_of_the_keeper::EndOfTheKeeper;
use super::expired_limit::ExpiredLimit;
use super::failure_of_the_provider::failure_of_the_provider;
use super::harness_tools::{
    HarnessToolCall, HarnessToolsSetup, ToolAnswer, ToolRequest, ToolSocket, ToolSocketNews,
};
use super::incoming::Incoming;
use super::opening_clock::OpeningClock;
use super::opening_failure::OpeningFailure;
use super::permission_description::description_of;
use super::permission_mode::mode_to_set;
use super::process_group::ProcessGroup;
use super::session_error::KEEPER_WAS_KILLED;
use super::stopped_group::StoppedGroup;
use super::tool_calls_of_the_turn::ToolCallsOfTheTurn;
use super::turn_clock::TurnClock;
use super::unfinished_message::UnfinishedMessage;
use super::wire_form::{wire_json, wire_name, wire_value};
use super::{
    AgentCapabilities, AgentProcess, EventDraft, PermissionBoundary, SessionError, SessionEvent,
    SessionLimits, SessionSetup,
};

const CLIENT_NAME: &str = "artel";
const STAGE_OF_THE_KEEPER: &str = "keeper";
const STAGE_OF_THE_MODE: &str = "session/set_mode";
const NO_TURN_TAKES_THE_CALL: &str = "no turn of the step is running: the harness takes a call \
                                      of its tools only during a turn";
const ENDED_BEHIND_AN_OPEN_CONNECTION: &str =
    "the keeper of the agent has ended while the agent kept its connection open";

pub struct AcpSession {
    link: AgentConnection,
    group: ProcessGroup,
    limits: SessionLimits,
    clock_of_the_turn: Option<TurnClock>,
    session: SessionId,
    capabilities: AgentCapabilities,
    permission_mode: Option<String>,
    loaded: bool,
    opening_drafts: Vec<EventDraft>,
    boundary: PermissionBoundary,
    open_turn: Option<u64>,
    last_turn: Option<u64>,
    cancel_requested: bool,
    unfinished_message: UnfinishedMessage,
    tool_calls: ToolCallsOfTheTurn,
    usage_of_the_turn: Option<Value>,
    permission_requests_with_the_human: Vec<(String, Responder<RequestPermissionResponse>)>,
    harness_tools: Option<ToolSocket>,
    ready_events: VecDeque<SessionEvent>,
}

struct OpenedSession {
    session: SessionId,
    capabilities: AgentCapabilities,
    permission_mode: Option<String>,
    loaded: bool,
    told_while_opening: Vec<Incoming>,
}

struct ModeOfTheSession {
    mode: Option<String>,
    told_before_it_was_set: Vec<Incoming>,
}

struct Conversation {
    session: SessionId,
    modes: Option<SessionModeState>,
    loaded: bool,
}

impl AcpSession {
    pub async fn open(process: AgentProcess, setup: SessionSetup) -> Result<Self, SessionError> {
        let AgentProcess {
            pid,
            started_at,
            group,
            to_agent,
            from_agent,
        } = process;
        let harness_tools = match setup
            .harness_tools
            .as_ref()
            .map(listening_socket)
            .transpose()
        {
            Ok(harness_tools) => harness_tools,
            Err(failure) => {
                let stage = "tool socket";
                return Err(refusal_after(OpeningFailure { stage, failure }, group).await);
            }
        };
        let mut link = match AgentConnection::over(to_agent, from_agent).await {
            Ok(link) => link,
            Err(failure) => {
                let stage = "connect";
                return Err(refusal_after(OpeningFailure { stage, failure }, group).await);
            }
        };
        let opening = tokio::select! {
            biased;
            opening = open_over(&mut link, &setup) => opening,
            () = group.loss_of_the_keeper() => Err(OpeningFailure {
                stage: STAGE_OF_THE_KEEPER,
                failure: KEEPER_WAS_KILLED.to_owned(),
            }),
        };
        match opening {
            Ok(opened) => {
                let mut session = Self {
                    opening_drafts: opening_drafts(pid, started_at, &opened),
                    link,
                    group,
                    limits: setup.limits,
                    clock_of_the_turn: None,
                    session: opened.session,
                    capabilities: opened.capabilities,
                    permission_mode: opened.permission_mode,
                    loaded: opened.loaded,
                    boundary: setup.boundary,
                    open_turn: None,
                    last_turn: None,
                    cancel_requested: false,
                    unfinished_message: UnfinishedMessage::default(),
                    tool_calls: ToolCallsOfTheTurn::default(),
                    usage_of_the_turn: None,
                    permission_requests_with_the_human: Vec::new(),
                    harness_tools,
                    ready_events: VecDeque::new(),
                };
                for incoming in opened.told_while_opening {
                    session.take(incoming);
                }
                Ok(session)
            }
            Err(opening_failure) => {
                drop(link);
                Err(refusal_after(opening_failure, group).await)
            }
        }
    }

    pub fn id(&self) -> &str {
        &self.session.0
    }

    pub fn was_loaded(&self) -> bool {
        self.loaded
    }

    pub fn capabilities(&self) -> &AgentCapabilities {
        &self.capabilities
    }

    pub fn opening_drafts(&self) -> &[EventDraft] {
        &self.opening_drafts
    }

    pub fn prompt(&mut self, turn: u64, text: &str) -> Result<(), SessionError> {
        if let Some(turn) = self.open_turn {
            return Err(SessionError::TurnInProgress { turn });
        }
        let Some(report) = self.link.reporter() else {
            return Err(SessionError::ConnectionClosed {
                reason: "the connection has ended".to_owned(),
            });
        };
        self.link
            .connection
            .prepare_request(PromptRequest::new(
                self.session.clone(),
                vec![ContentBlock::from(text)],
            ))
            .on_receiving_result(move |answer| {
                future::ready(Incoming::PromptAnswered(answer).deliver(&report))
            })
            .map_err(connection_closed)?;
        self.finish_the_message();
        self.open_turn = Some(turn);
        self.last_turn = Some(turn);
        self.clock_of_the_turn = Some(TurnClock::started(self.limits));
        self.tool_calls = ToolCallsOfTheTurn::default();
        self.usage_of_the_turn = None;
        Ok(())
    }

    pub fn limit_the_next_turns(&mut self, limits: SessionLimits) {
        self.limits = limits;
    }

    pub fn cancel(&mut self) -> Result<(), SessionError> {
        if self.open_turn.is_none() {
            return Ok(());
        }
        self.link
            .connection
            .send_notification(CancelNotification::new(self.session.clone()))
            .map_err(connection_closed)?;
        self.report_all_that_was_told();
        self.cancel_requested = true;
        self.count_the_answer_to_the_cancel();
        self.answer_cancelled_to_the_open_permission_requests();
        Ok(())
    }

    pub fn decide_permission(&mut self, request: &str, option: &str) -> Result<(), SessionError> {
        let Some(position) = self
            .permission_requests_with_the_human
            .iter()
            .position(|(open_request, _)| open_request == request)
        else {
            return Err(SessionError::PermissionRequestNotOpen {
                request: request.to_owned(),
            });
        };
        let (_, responder) = self.permission_requests_with_the_human.remove(position);
        if self.permission_requests_with_the_human.is_empty()
            && let Some(clock) = &mut self.clock_of_the_turn
        {
            clock.go_on_after_the_human();
        }
        responder
            .respond(selected(PermissionOptionId::new(option)))
            .map_err(connection_closed)
    }

    pub async fn next_event(&mut self) -> SessionEvent {
        loop {
            if let Some(event) = self.ready_events.pop_front() {
                return event;
            }
            tokio::select! {
                biased;
                () = self.group.loss_of_the_keeper() => {
                    self.group.end();
                    self.take_all_already_told();
                    self.close(KEEPER_WAS_KILLED.to_owned());
                }
                limit = expired_limit_of(self.clock_of_the_turn.as_ref()) => {
                    self.take_expired_limit(limit);
                }
                incoming = self.link.next() => match incoming {
                    Some(incoming) => self.take(incoming),
                    None => {
                        let reason = self.link.closing_reason().await;
                        self.close(reason);
                    }
                },
                news = news_of(&mut self.harness_tools) => self.take_news_of_the_tools(news),
                () = self.unfinished_message.ended_by_silence(), if self.open_turn.is_none() => {
                    self.finish_the_message();
                }
            }
        }
    }

    fn take_expired_limit(&mut self, limit: ExpiredLimit) {
        match limit {
            ExpiredLimit::Turn => self.cancel_the_turn_over_its_limit(),
            ExpiredLimit::Silence => {
                if self.group.leader_has_ended() {
                    self.group.end();
                    self.take_all_already_told();
                    self.close(ENDED_BEHIND_AN_OPEN_CONNECTION.to_owned());
                } else {
                    self.hear_the_agent();
                }
            }
            ExpiredLimit::AnswerToCancel => {
                self.take_all_already_told();
                if self.open_turn.is_some() {
                    self.close(format!(
                        "the agent did not answer the cancel within {:?} and was stopped",
                        self.limits.answer_to_cancel
                    ));
                }
            }
        }
    }

    fn cancel_the_turn_over_its_limit(&mut self) {
        let Some(turn) = self.open_turn else {
            return;
        };
        self.report_all_that_was_told();
        self.ready_events
            .push_back(SessionEvent::TurnTimedOut { turn });
        self.count_the_answer_to_the_cancel();
        let _the_closed_connection_ends_the_stream = self.cancel();
    }

    fn take_all_already_told(&mut self) {
        while let Some(incoming) = self.link.next_already_told() {
            self.take(incoming);
        }
    }

    fn close(&mut self, reason: String) {
        self.group.end();
        let reason = if self.group.keeper_was_lost() {
            KEEPER_WAS_KILLED.to_owned()
        } else {
            reason
        };
        self.report_all_that_was_told();
        self.clock_of_the_turn = None;
        if let Some(turn) = self.open_turn.take() {
            self.ready_events.push_back(SessionEvent::TurnFailed {
                turn,
                failure: reason.clone(),
                provider_failure: None,
            });
        }
        self.ready_events.push_back(SessionEvent::Closed { reason });
    }

    fn hear_the_agent(&mut self) {
        if let Some(clock) = &mut self.clock_of_the_turn {
            clock.hear_the_agent();
        }
    }

    fn count_the_answer_to_the_cancel(&mut self) {
        if let Some(clock) = &mut self.clock_of_the_turn {
            clock.count_the_answer_to_the_cancel();
        }
    }

    fn take_news_of_the_tools(&mut self, news: ToolSocketNews) {
        self.hear_the_agent();
        match news {
            ToolSocketNews::BridgeConnected => {
                self.ready_events.push_back(SessionEvent::ToolsConnected);
            }
            ToolSocketNews::Called(pending_call) => {
                let answer = self.take_tool_call(&pending_call.request);
                pending_call.answer(answer);
            }
        }
    }

    fn take_tool_call(&mut self, request: &ToolRequest) -> ToolAnswer {
        let turn = match self.open_turn {
            Some(turn) if !self.cancel_requested => turn,
            _ => return ToolAnswer::refused(NO_TURN_TAKES_THE_CALL),
        };
        match HarnessToolCall::read(request) {
            Ok(call) => {
                let answer = ToolAnswer::taken(call.tool().answer_to_a_taken_call());
                self.finish_the_message();
                self.ready_events
                    .push_back(SessionEvent::ToolCalled { turn, call });
                answer
            }
            Err(refusal) => ToolAnswer::refused(refusal),
        }
    }

    fn take(&mut self, incoming: Incoming) {
        self.hear_the_agent();
        match incoming {
            Incoming::Update(notification) => self.take_update(notification.update),
            Incoming::PermissionRequest { request, responder } => {
                self.take_permission_request(request, responder);
            }
            Incoming::PromptAnswered(Err(failure)) if is_incoming_transport_closed(&failure) => {}
            Incoming::PromptAnswered(answer) => self.end_the_turn(answer),
            Incoming::SessionLoaded(_) | Incoming::ModeSet(_) => {}
        }
    }

    fn take_update(&mut self, update: SessionUpdate) {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                self.unfinished_message.add(&text_of(chunk.content));
            }
            SessionUpdate::ToolCall(tool_call) => {
                let told = wire_json(&tool_call);
                let ToolCallUpdate {
                    tool_call_id,
                    fields,
                    ..
                } = tool_call.into();
                self.take_progress_of_a_tool_call(&tool_call_id, &fields, told);
            }
            SessionUpdate::ToolCallUpdate(tool_call) => self.take_progress_of_a_tool_call(
                &tool_call.tool_call_id,
                &tool_call.fields,
                wire_json(&tool_call),
            ),
            SessionUpdate::CurrentModeUpdate(update) => {
                self.take_the_mode_of_the_agent(update.current_mode_id.0.to_string());
            }
            SessionUpdate::UsageUpdate(usage) => self.usage_of_the_turn = Some(wire_value(&usage)),
            _ => {}
        }
    }

    fn take_progress_of_a_tool_call(
        &mut self,
        call: &ToolCallId,
        fields: &ToolCallUpdateFields,
        told: String,
    ) {
        if let Some((kind, body)) = self
            .tool_calls
            .report_of_a_visible_change(call, fields, told)
        {
            self.draft(kind, body);
        }
        if self.open_turn.is_none() {
            self.report_all_that_was_told();
        }
    }

    fn take_the_mode_of_the_agent(&mut self, mode: String) {
        if self.permission_mode.as_ref() == Some(&mode) {
            return;
        }
        self.finish_the_message();
        let changed = EventKind::PermissionModeChanged {
            from: self.permission_mode.replace(mode.clone()),
            to: mode,
        };
        self.ready_events
            .push_back(SessionEvent::Draft(Box::new(EventDraft::of_turn(
                self.open_turn,
                changed,
                None,
            ))));
    }

    fn take_permission_request(
        &mut self,
        request: RequestPermissionRequest,
        responder: Responder<RequestPermissionResponse>,
    ) {
        let turn = match self.open_turn {
            Some(turn) if !self.cancel_requested => turn,
            _ => {
                let _the_closed_connection_ends_the_stream = responder.respond(cancelled());
                return;
            }
        };
        let call = request.tool_call.tool_call_id.0.to_string();
        let description = description_of(&call, &request.tool_call.fields);
        match self.boundary.option_allowing_once(&request) {
            Some(option) => {
                let decided = EventKind::PermissionDecided {
                    request: call,
                    option: option.0.to_string(),
                };
                if responder.respond(selected(option)).is_ok() {
                    self.draft(decided, description);
                }
            }
            None => {
                self.finish_the_message();
                if let Some(clock) = &mut self.clock_of_the_turn {
                    clock.stand_while_the_human_decides();
                }
                self.permission_requests_with_the_human
                    .push((call.clone(), responder));
                self.ready_events
                    .push_back(SessionEvent::PermissionRequested {
                        turn,
                        request: PermissionRequest {
                            request: call,
                            description,
                            options: request
                                .options
                                .iter()
                                .map(|option| PermissionOption {
                                    id: option.option_id.0.to_string(),
                                    name: option.name.clone(),
                                    kind: wire_name(&option.kind),
                                })
                                .collect(),
                        },
                    });
            }
        }
    }

    fn end_the_turn(&mut self, answer: Result<PromptResponse, Error>) {
        self.report_all_that_was_told();
        self.answer_cancelled_to_the_open_permission_requests();
        self.cancel_requested = false;
        self.clock_of_the_turn = None;
        let Some(turn) = self.open_turn.take() else {
            return;
        };
        self.ready_events.push_back(match answer {
            Ok(response) => SessionEvent::TurnEnded {
                turn,
                stop_reason: wire_name(&response.stop_reason),
                usage: self.usage_of_the_turn.take(),
            },
            Err(failure) => SessionEvent::TurnFailed {
                turn,
                failure: failure.to_string(),
                provider_failure: failure_of_the_provider(&failure),
            },
        });
    }

    fn draft(&mut self, kind: EventKind, body: String) {
        self.finish_the_message();
        let draft = self.draft_of_an_update(kind, body);
        self.ready_events
            .push_back(SessionEvent::Draft(Box::new(draft)));
    }

    fn report_all_that_was_told(&mut self) {
        self.finish_the_message();
        for (last_update_at, kind, body) in self.tool_calls.reports_of_the_rest() {
            let mut draft = self.draft_of_an_update(kind, body);
            draft.occurrence.time = last_update_at;
            self.ready_events
                .push_back(SessionEvent::Draft(Box::new(draft)));
        }
    }

    fn finish_the_message(&mut self) {
        let Some(message) = self.unfinished_message.take() else {
            return;
        };
        let draft = self.draft_of_an_update(EventKind::AgentMessage, message);
        self.ready_events
            .push_back(SessionEvent::Draft(Box::new(draft)));
    }

    fn draft_of_an_update(&self, kind: EventKind, body: String) -> EventDraft {
        match (self.open_turn, self.last_turn) {
            (Some(open_turn), _) if !self.cancel_requested => {
                EventDraft::of_turn(Some(open_turn), kind, Some(body))
            }
            (Some(stopped_or_ended_turn), _) | (None, Some(stopped_or_ended_turn)) => {
                EventDraft::late_for_turn(stopped_or_ended_turn, kind, Some(body))
            }
            (None, None) => EventDraft::of_turn(None, kind, Some(body)),
        }
    }

    fn answer_cancelled_to_the_open_permission_requests(&mut self) {
        for (_, responder) in self.permission_requests_with_the_human.drain(..) {
            let _the_closed_connection_ends_the_stream = responder.respond(cancelled());
        }
    }
}

fn opening_drafts(pid: u32, started_at: Timestamp, opened: &OpenedSession) -> Vec<EventDraft> {
    let mut kinds = vec![
        EventKind::AgentStarted { pid, started_at },
        opened.capabilities.event_kind(),
    ];
    if let Some(mode) = &opened.permission_mode {
        kinds.push(EventKind::PermissionModeSet { mode: mode.clone() });
    }
    if opened.loaded {
        kinds.push(EventKind::SessionLoaded {
            session: opened.session.0.to_string(),
        });
    }
    kinds
        .into_iter()
        .map(|kind| EventDraft::of_turn(None, kind, None))
        .collect()
}

async fn refusal_after(
    OpeningFailure { stage, failure }: OpeningFailure,
    group: ProcessGroup,
) -> SessionError {
    let StoppedGroup {
        printed,
        end_of_the_keeper,
    } = group.stop().await;
    match end_of_the_keeper {
        EndOfTheKeeper::GaveUp => SessionError::KeeperGaveUp { reason: printed },
        EndOfTheKeeper::Lost => SessionError::KeeperLost { printed },
        EndOfTheKeeper::Ordinary => SessionError::NotOpened {
            stage,
            failure,
            printed,
        },
    }
}

async fn open_over(
    link: &mut AgentConnection,
    setup: &SessionSetup,
) -> Result<OpenedSession, OpeningFailure> {
    let clock = OpeningClock::started(setup.limits.opening);
    let initialization = link
        .connection
        .send_request(
            InitializeRequest::new(ProtocolVersion::V1)
                .client_info(Implementation::new(CLIENT_NAME, env!("CARGO_PKG_VERSION"))),
        )
        .block_task();
    let initialized = clock
        .in_time("initialize", async {
            initialization.await.map_err(failure_at("initialize"))
        })
        .await?;
    if initialized.protocol_version != ProtocolVersion::V1 {
        return Err(OpeningFailure {
            stage: "initialize",
            failure: format!(
                "the agent answered with protocol version {:?}",
                initialized.protocol_version
            ),
        });
    }
    let agent = initialized.agent_capabilities;
    let Conversation {
        session,
        modes,
        loaded,
    } = conversation_over(link, setup, &clock, agent.load_session).await?;
    let ModeOfTheSession {
        mode: permission_mode,
        told_before_it_was_set: told_while_opening,
    } = permission_mode_set_over(link, setup, &clock, &session, modes.as_ref()).await?;
    Ok(OpenedSession {
        session,
        capabilities: AgentCapabilities {
            load_session: agent.load_session,
            mcp_http: agent.mcp_capabilities.http,
            mcp_sse: agent.mcp_capabilities.sse,
            modes: modes
                .into_iter()
                .flat_map(|modes| modes.available_modes)
                .map(|mode| mode.id.0.to_string())
                .collect(),
        },
        permission_mode,
        loaded,
        told_while_opening,
    })
}

async fn conversation_over(
    link: &mut AgentConnection,
    setup: &SessionSetup,
    clock: &OpeningClock,
    agent_loads_sessions: bool,
) -> Result<Conversation, OpeningFailure> {
    let tool_servers: Vec<McpServer> = setup
        .harness_tools
        .iter()
        .map(|harness_tools| {
            let bridge = &harness_tools.bridge;
            McpServer::Stdio(
                McpServerStdio::new(&bridge.name, &bridge.program).args(bridge.arguments.clone()),
            )
        })
        .collect();
    let session_to_load = setup
        .previous_session
        .as_ref()
        .filter(|_| agent_loads_sessions);
    if let Some(session_to_load) = session_to_load {
        let session = SessionId::new(session_to_load.as_str());
        let loading = loaded_over(link, setup, &session, tool_servers.clone());
        if let Some(loaded) = clock.in_time("session/load", loading).await? {
            return Ok(Conversation {
                session,
                modes: loaded.modes,
                loaded: true,
            });
        }
    }
    let new_session = link
        .connection
        .send_request(NewSessionRequest::new(&setup.directory).mcp_servers(tool_servers))
        .block_task();
    let opened = clock
        .in_time("session/new", async {
            new_session.await.map_err(failure_at("session/new"))
        })
        .await?;
    Ok(Conversation {
        session: opened.session_id,
        modes: opened.modes,
        loaded: false,
    })
}

async fn permission_mode_set_over(
    link: &mut AgentConnection,
    setup: &SessionSetup,
    clock: &OpeningClock,
    session: &SessionId,
    declared_modes: Option<&SessionModeState>,
) -> Result<ModeOfTheSession, OpeningFailure> {
    let mode_to_set =
        mode_to_set(setup.permission_mode.as_deref(), declared_modes).map_err(|failure| {
            OpeningFailure {
                stage: STAGE_OF_THE_MODE,
                failure,
            }
        })?;
    let Some(mode) = mode_to_set else {
        return Ok(ModeOfTheSession {
            mode: None,
            told_before_it_was_set: Vec::new(),
        });
    };
    let setting = told_until_the_mode_is_set(link, session, mode.clone());
    Ok(ModeOfTheSession {
        told_before_it_was_set: clock.in_time(STAGE_OF_THE_MODE, setting).await?,
        mode: Some(mode.0.to_string()),
    })
}

async fn told_until_the_mode_is_set(
    link: &mut AgentConnection,
    session: &SessionId,
    mode: SessionModeId,
) -> Result<Vec<Incoming>, OpeningFailure> {
    let Some(report) = link.reporter() else {
        return Err(OpeningFailure {
            stage: STAGE_OF_THE_MODE,
            failure: link.closing_reason().await,
        });
    };
    link.connection
        .prepare_request(SetSessionModeRequest::new(session.clone(), mode))
        .on_receiving_result(move |answer| {
            future::ready(Incoming::ModeSet(answer).deliver(&report))
        })
        .map_err(failure_at(STAGE_OF_THE_MODE))?;
    let mut told = Vec::new();
    loop {
        match link.next().await {
            Some(Incoming::ModeSet(answer)) => {
                answer.map_err(failure_at(STAGE_OF_THE_MODE))?;
                return Ok(told);
            }
            Some(Incoming::PermissionRequest { responder, .. }) => {
                responder
                    .respond(cancelled())
                    .map_err(failure_at(STAGE_OF_THE_MODE))?;
            }
            Some(incoming) if tells_the_mode(&incoming) => {}
            Some(incoming) => told.push(incoming),
            None => {
                return Err(OpeningFailure {
                    stage: STAGE_OF_THE_MODE,
                    failure: link.closing_reason().await,
                });
            }
        }
    }
}

fn tells_the_mode(incoming: &Incoming) -> bool {
    matches!(
        incoming,
        Incoming::Update(notification)
            if matches!(notification.update, SessionUpdate::CurrentModeUpdate(_))
    )
}

async fn loaded_over(
    link: &mut AgentConnection,
    setup: &SessionSetup,
    session: &SessionId,
    tool_servers: Vec<McpServer>,
) -> Result<Option<LoadSessionResponse>, OpeningFailure> {
    let Some(report) = link.reporter() else {
        return Err(OpeningFailure {
            stage: "session/load",
            failure: link.closing_reason().await,
        });
    };
    link.connection
        .prepare_request(
            LoadSessionRequest::new(session.clone(), &setup.directory).mcp_servers(tool_servers),
        )
        .on_receiving_result(move |answer| {
            future::ready(Incoming::SessionLoaded(answer).deliver(&report))
        })
        .map_err(failure_at("session/load"))?;
    loop {
        match link.next().await {
            Some(Incoming::SessionLoaded(answer)) => return Ok(answer.ok()),
            Some(Incoming::PermissionRequest { responder, .. }) => {
                responder
                    .respond(cancelled())
                    .map_err(failure_at("session/load"))?;
            }
            Some(Incoming::Update(_) | Incoming::ModeSet(_) | Incoming::PromptAnswered(_)) => {}
            None => {
                return Err(OpeningFailure {
                    stage: "session/load",
                    failure: link.closing_reason().await,
                });
            }
        }
    }
}

fn listening_socket(harness_tools: &HarnessToolsSetup) -> Result<ToolSocket, String> {
    ToolSocket::bind(&harness_tools.socket)
        .map_err(|failure| format!("{}: {failure}", harness_tools.socket.display()))
}

async fn news_of(harness_tools: &mut Option<ToolSocket>) -> ToolSocketNews {
    match harness_tools {
        Some(harness_tools) => harness_tools.next().await,
        None => future::pending().await,
    }
}

async fn expired_limit_of(clock_of_the_turn: Option<&TurnClock>) -> ExpiredLimit {
    match clock_of_the_turn {
        Some(clock) => clock.next_expired_limit().await,
        None => future::pending().await,
    }
}

fn failure_at(stage: &'static str) -> impl Fn(Error) -> OpeningFailure {
    move |failure| OpeningFailure {
        stage,
        failure: failure.to_string(),
    }
}

fn connection_closed(failure: Error) -> SessionError {
    SessionError::ConnectionClosed {
        reason: failure.to_string(),
    }
}

fn selected(option: PermissionOptionId) -> RequestPermissionResponse {
    RequestPermissionResponse::new(RequestPermissionOutcome::Selected(
        SelectedPermissionOutcome::new(option),
    ))
}

fn cancelled() -> RequestPermissionResponse {
    RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled)
}

fn text_of(content: ContentBlock) -> String {
    match content {
        ContentBlock::Text(text) => text.text,
        not_a_text => wire_json(&not_a_text),
    }
}
