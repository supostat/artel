use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, ContentBlock, ContentChunk, CurrentModeUpdate,
    Implementation, InitializeRequest, InitializeResponse, LoadSessionRequest, LoadSessionResponse,
    McpServer, NewSessionRequest, NewSessionResponse, PromptRequest, PromptResponse, SessionId,
    SessionMode, SessionModeState, SessionNotification, SessionUpdate, SetSessionModeRequest,
    SetSessionModeResponse,
};
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{
    Agent, Client, Error, ErrorCode, LineDirection, Stdio, on_receive_notification,
    on_receive_request,
};
use tokio::sync::watch;

use super::exit_line::ExitLine;
use super::open_session::OpenSession;
use super::tool_servers::ToolServers;
use super::turn::Turn;
use super::turn_run::{TurnRun, failure_of};
use super::{Scenario, ScenarioState};

const NAME: &str = "artel-fake-agent";

#[derive(Clone)]
pub struct ScriptedAgent {
    scenario: Arc<Scenario>,
    state: Arc<ScenarioState>,
    sessions: Arc<Mutex<HashMap<SessionId, OpenSession>>>,
}

impl ScriptedAgent {
    pub fn new(scenario: Scenario, state: ScenarioState) -> Self {
        Self {
            scenario: Arc::new(scenario),
            state: Arc::new(state),
            sessions: Arc::default(),
        }
    }

    pub async fn serve_on_stdio(self) -> Result<(), Error> {
        Agent
            .v1()
            .name(NAME)
            .on_receive_request(
                {
                    let agent = self.clone();
                    async move |_request: InitializeRequest, responder, _connection| {
                        responder.respond(agent.initialize())
                    }
                },
                on_receive_request!(),
            )
            .on_receive_request(
                {
                    let agent = self.clone();
                    async move |request: NewSessionRequest, responder, _connection| {
                        responder.respond_with_result(agent.new_session(request).await)
                    }
                },
                on_receive_request!(),
            )
            .on_receive_request(
                {
                    let agent = self.clone();
                    async move |request: LoadSessionRequest, responder, connection| {
                        responder
                            .respond_with_result(agent.load_session(request, &connection).await)
                    }
                },
                on_receive_request!(),
            )
            .on_receive_request(
                {
                    let agent = self.clone();
                    async move |request: SetSessionModeRequest, responder, connection| {
                        responder.respond_with_result(agent.set_mode(&request, &connection))
                    }
                },
                on_receive_request!(),
            )
            .on_receive_request(
                {
                    let agent = self.clone();
                    async move |request: PromptRequest,
                                responder,
                                connection: ConnectionTo<Client>| {
                        match agent.begin_turn(&request, connection.clone()) {
                            Ok((run, turn)) => {
                                connection.spawn(agent.clone().play(run, turn, responder))
                            }
                            Err(refusal) => responder.respond_with_error(refusal),
                        }
                    }
                },
                on_receive_request!(),
            )
            .on_receive_notification(
                {
                    let agent = self.clone();
                    async move |notification: CancelNotification, _connection| {
                        agent.cancel_turn_of(&notification.session_id);
                        Ok(())
                    }
                },
                on_receive_notification!(),
            )
            .connect_to(Stdio::new().with_debug(exit_at_the_exit_line))
            .await
    }

    fn initialize(&self) -> InitializeResponse {
        InitializeResponse::new(ProtocolVersion::V1)
            .agent_capabilities(AgentCapabilities::new().load_session(self.scenario.load_session()))
            .agent_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn new_session(&self, request: NewSessionRequest) -> Result<NewSessionResponse, Error> {
        let tool_servers = self.tool_servers_of_session(&request.mcp_servers).await?;
        let session = self
            .state
            .open_session()
            .map_err(failure_of("new session"))?;
        self.sessions().insert(
            session.clone(),
            OpenSession::in_directory(request.cwd, tool_servers),
        );
        Ok(NewSessionResponse::new(session).modes(self.modes()))
    }

    fn modes(&self) -> Option<SessionModeState> {
        let declared = self.scenario.modes();
        let mode_at_the_start = declared.first()?;
        Some(SessionModeState::new(
            mode_at_the_start.clone(),
            declared
                .iter()
                .map(|mode| SessionMode::new(mode.clone(), mode.clone()))
                .collect(),
        ))
    }

    fn set_mode(
        &self,
        request: &SetSessionModeRequest,
        connection: &ConnectionTo<Client>,
    ) -> Result<SetSessionModeResponse, Error> {
        let mode = &request.mode_id.0;
        if !self.sessions().contains_key(&request.session_id) {
            return Err(session_not_open(&request.session_id));
        }
        if !self.scenario.takes_mode(mode) {
            return Err(Error::new(
                ErrorCode::INVALID_PARAMS,
                format!("mode {mode} is not available"),
            ));
        }
        self.state
            .record_mode(mode)
            .map_err(failure_of("mode record"))?;
        let mode_at_the_start = self.scenario.modes().first().map(String::as_str);
        for announced in mode_at_the_start.into_iter().chain([mode.as_ref()]) {
            connection.send_notification(SessionNotification::new(
                request.session_id.clone(),
                SessionUpdate::CurrentModeUpdate(CurrentModeUpdate::new(announced.to_owned())),
            ))?;
        }
        Ok(SetSessionModeResponse::new())
    }

    async fn tool_servers_of_session(&self, offered: &[McpServer]) -> Result<ToolServers, Error> {
        if self.scenario.starts_tool_servers() {
            ToolServers::started(offered).await
        } else {
            Ok(ToolServers::none())
        }
    }

    async fn load_session(
        &self,
        request: LoadSessionRequest,
        connection: &ConnectionTo<Client>,
    ) -> Result<LoadSessionResponse, Error> {
        if !self.scenario.load_session() {
            return Err(Error::method_not_found());
        }
        let history = self
            .state
            .history_of(&request.session_id)
            .map_err(failure_of("session history"))?
            .ok_or_else(|| session_not_open(&request.session_id))?;
        for update in history {
            connection
                .send_notification(SessionNotification::new(request.session_id.clone(), update))?;
        }
        let tool_servers = self.tool_servers_of_session(&request.mcp_servers).await?;
        self.sessions().insert(
            request.session_id,
            OpenSession::in_directory(request.cwd, tool_servers),
        );
        Ok(LoadSessionResponse::new().modes(self.modes()))
    }

    fn begin_turn(
        &self,
        request: &PromptRequest,
        connection: ConnectionTo<Client>,
    ) -> Result<(TurnRun, Arc<Turn>), Error> {
        let mut sessions = self.sessions();
        let session = sessions
            .get_mut(&request.session_id)
            .ok_or_else(|| session_not_open(&request.session_id))?;
        if session.has_turn_in_progress() {
            return Err(Error::new(
                ErrorCode::INVALID_REQUEST,
                format!("session {} has a turn in progress", request.session_id),
            ));
        }
        let prompt = text_of(&request.prompt);
        let number = self
            .state
            .take_turn(&prompt)
            .map_err(failure_of("turn counter"))?;
        self.state
            .remember(
                &request.session_id,
                &SessionUpdate::UserMessageChunk(ContentChunk::new(ContentBlock::from(
                    prompt.as_str(),
                ))),
            )
            .map_err(failure_of("session history"))?;
        let turn = match self.turn_expecting(number, &prompt) {
            Ok(turn) => turn,
            Err(mismatch) => {
                self.state
                    .record_mismatch(number, &mismatch)
                    .map_err(failure_of("mismatch record"))?;
                return Err(Error::new(ErrorCode::INTERNAL_ERROR, mismatch));
            }
        };
        let (cancel, cancellation) = watch::channel(false);
        let (directory, tool_servers) = session.begin_turn(cancel);
        let run = TurnRun {
            connection,
            state: Arc::clone(&self.state),
            session: request.session_id.clone(),
            directory,
            tool_servers,
            number,
            cancellation,
        };
        Ok((run, turn))
    }

    fn turn_expecting(&self, number: u64, prompt: &str) -> Result<Arc<Turn>, String> {
        let Some(turn) = self.scenario.turn(number) else {
            return Err(format!(
                "scenario has {} turns and no turn {number}",
                self.scenario.turn_count()
            ));
        };
        let missing = turn.expectations_missing_in(prompt);
        if !missing.is_empty() {
            return Err(format!(
                "prompt of turn {number} lacks {missing:?}; the prompt was:\n{prompt}"
            ));
        }
        Ok(turn)
    }

    async fn play(
        self,
        mut run: TurnRun,
        turn: Arc<Turn>,
        responder: Responder<PromptResponse>,
    ) -> Result<(), Error> {
        let session = run.session.clone();
        let outcome = run.play(turn.actions()).await;
        if let Some(open) = self.sessions().get_mut(&session) {
            open.end_turn();
        }
        responder.respond_with_result(outcome.map(PromptResponse::new))?;
        run.play(turn.actions_after_the_end()).await?;
        Ok(())
    }

    fn cancel_turn_of(&self, session: &SessionId) {
        if let Some(open) = self.sessions().get(session) {
            open.cancel_turn();
        }
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<SessionId, OpenSession>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn text_of(prompt: &[ContentBlock]) -> String {
    prompt
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn session_not_open(session: &SessionId) -> Error {
    Error::new(
        ErrorCode::RESOURCE_NOT_FOUND,
        format!("session {session} is not open"),
    )
}

fn exit_at_the_exit_line(line: &str, direction: LineDirection) {
    if direction != LineDirection::Stdout {
        return;
    }
    if let Some(code) = ExitLine::code_in(line) {
        std::process::exit(code);
    }
}
