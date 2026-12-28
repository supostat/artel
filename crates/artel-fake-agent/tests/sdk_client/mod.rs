#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, InitializeRequest, InitializeResponse, LoadSessionRequest,
    LoadSessionResponse, NewSessionRequest, PromptRequest, PromptResponse,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionId, SessionNotification, SessionUpdate, StopReason, ToolCall,
};
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{
    Agent, ByteStreams, Client, Error, on_receive_notification, on_receive_request,
};
use artel_fake_agent::{ScenarioState, workspace_binary};
use tempfile::TempDir;
use tokio::process::{Child, Command};
use tokio::sync::oneshot;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

const LONGEST_CONVERSATION: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    Update(SessionUpdate),
    PermissionRequest(RequestPermissionRequest),
    CancelSent,
    TurnEnded(StopReason),
}

#[derive(Clone)]
pub struct Conversation {
    connection: ConnectionTo<Agent>,
    seen: Arc<Mutex<Vec<Seen>>>,
    permissions: Arc<Mutex<Permissions>>,
    process: Arc<tokio::sync::Mutex<Child>>,
}

#[derive(Default)]
struct Permissions {
    chosen_option: Option<String>,
    unanswered: Vec<Responder<RequestPermissionResponse>>,
}

pub struct Stage {
    state: TempDir,
    directory: TempDir,
}

impl Stage {
    pub fn new() -> Self {
        Self {
            state: tempfile::tempdir().expect("state directory"),
            directory: tempfile::tempdir().expect("session directory"),
        }
    }

    pub fn state_directory(&self) -> &Path {
        self.state.path()
    }

    pub fn session_directory(&self) -> &Path {
        self.directory.path()
    }

    pub fn state(&self) -> ScenarioState {
        ScenarioState::open(self.state.path()).expect("state of the scenario")
    }
}

pub fn fake_agent() -> PathBuf {
    workspace_binary("artel-fake-agent", "artel-fake-agent").expect("binary of the fake agent")
}

pub fn scenario(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("scenarios")
        .join(format!("{name}.toml"))
}

pub async fn converse<Outcome>(
    scenario_name: &str,
    stage: &Stage,
    conversation: impl AsyncFnOnce(Conversation) -> Result<Outcome, Error>,
) -> Outcome {
    let mut process = Command::new(fake_agent())
        .arg("--scenario")
        .arg(scenario(scenario_name))
        .arg("--state")
        .arg(stage.state_directory())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("process of the fake agent");
    let to_agent = process.stdin.take().expect("stdin of the fake agent");
    let from_agent = process.stdout.take().expect("stdout of the fake agent");
    let process = Arc::new(tokio::sync::Mutex::new(process));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let permissions = Arc::new(Mutex::new(Permissions::default()));

    let connected = Client
        .v1()
        .name("test-client")
        .on_receive_notification(
            {
                let seen = Arc::clone(&seen);
                async move |notification: SessionNotification, _connection| {
                    seen.lock()
                        .expect("log of the conversation")
                        .push(Seen::Update(notification.update));
                    Ok(())
                }
            },
            on_receive_notification!(),
        )
        .on_receive_request(
            {
                let seen = Arc::clone(&seen);
                let permissions = Arc::clone(&permissions);
                async move |request: RequestPermissionRequest, responder, _connection| {
                    seen.lock()
                        .expect("log of the conversation")
                        .push(Seen::PermissionRequest(request));
                    let mut permissions = permissions.lock().expect("permission answers");
                    match &permissions.chosen_option {
                        Some(option) => responder.respond(RequestPermissionResponse::new(
                            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(
                                option.clone(),
                            )),
                        )),
                        None => {
                            permissions.unanswered.push(responder);
                            Ok(())
                        }
                    }
                }
            },
            on_receive_request!(),
        )
        .connect_with(
            ByteStreams::new(to_agent.compat_write(), from_agent.compat()),
            async |connection: ConnectionTo<Agent>| {
                conversation(Conversation {
                    connection,
                    seen,
                    permissions,
                    process: Arc::clone(&process),
                })
                .await
            },
        );
    tokio::time::timeout(LONGEST_CONVERSATION, connected)
        .await
        .expect("conversation that ends in time")
        .expect("conversation with the fake agent")
}

impl Conversation {
    pub async fn initialize(&self) -> Result<InitializeResponse, Error> {
        self.connection
            .send_request(InitializeRequest::new(ProtocolVersion::V1))
            .block_task()
            .await
    }

    pub async fn new_session(&self, directory: &Path) -> Result<SessionId, Error> {
        let response = self
            .connection
            .send_request(NewSessionRequest::new(directory))
            .block_task()
            .await?;
        Ok(response.session_id)
    }

    pub async fn load_session(
        &self,
        session: &SessionId,
        directory: &Path,
    ) -> Result<LoadSessionResponse, Error> {
        self.connection
            .send_request(LoadSessionRequest::new(session.clone(), directory))
            .block_task()
            .await
    }

    pub async fn prompt(&self, session: &SessionId, text: &str) -> Result<StopReason, Error> {
        let (deliver, answer) = oneshot::channel();
        let seen = Arc::clone(&self.seen);
        self.connection
            .prepare_request(PromptRequest::new(
                session.clone(),
                vec![ContentBlock::from(text)],
            ))
            .on_receiving_result(async move |answer: Result<PromptResponse, Error>| {
                let stop_reason = answer.map(|response| response.stop_reason);
                if let Ok(stop_reason) = &stop_reason {
                    seen.lock()
                        .expect("log of the conversation")
                        .push(Seen::TurnEnded(*stop_reason));
                }
                let _the_turn_is_no_longer_awaited = deliver.send(stop_reason);
                Ok(())
            })?;
        answer.await.expect("answer to the prompt")
    }

    pub fn answer_permissions_with(&self, option: &str) {
        self.permissions
            .lock()
            .expect("permission answers")
            .chosen_option = Some(option.to_owned());
    }

    pub fn cancel(&self, session: &SessionId) -> Result<(), Error> {
        self.note(Seen::CancelSent);
        self.connection
            .send_notification(CancelNotification::new(session.clone()))
    }

    pub fn answer_open_permissions_as_cancelled(&self) -> Result<(), Error> {
        let unanswered = std::mem::take(
            &mut self
                .permissions
                .lock()
                .expect("permission answers")
                .unanswered,
        );
        for responder in unanswered {
            responder.respond(RequestPermissionResponse::new(
                RequestPermissionOutcome::Cancelled,
            ))?;
        }
        Ok(())
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().expect("log of the conversation").clone()
    }

    pub fn messages(&self) -> Vec<String> {
        self.seen()
            .into_iter()
            .filter_map(|seen| match seen {
                Seen::Update(SessionUpdate::AgentMessageChunk(chunk)) => text_of(chunk.content),
                _ => None,
            })
            .collect()
    }

    pub fn tool_calls(&self) -> Vec<ToolCall> {
        self.seen()
            .into_iter()
            .filter_map(|seen| match seen {
                Seen::Update(SessionUpdate::ToolCall(tool_call)) => Some(tool_call),
                _ => None,
            })
            .collect()
    }

    pub fn permission_requests(&self) -> Vec<RequestPermissionRequest> {
        self.seen()
            .into_iter()
            .filter_map(|seen| match seen {
                Seen::PermissionRequest(request) => Some(request),
                _ => None,
            })
            .collect()
    }

    pub async fn exit_code(&self) -> Option<i32> {
        self.process
            .lock()
            .await
            .wait()
            .await
            .expect("exit of the fake agent")
            .code()
    }

    fn note(&self, seen: Seen) {
        self.seen
            .lock()
            .expect("log of the conversation")
            .push(seen);
    }
}

pub fn text_of(content: ContentBlock) -> Option<String> {
    match content {
        ContentBlock::Text(text) => Some(text.text),
        _ => None,
    }
}

pub fn message(text: &str) -> Seen {
    Seen::Update(SessionUpdate::AgentMessageChunk(
        agent_client_protocol::v1::schema::ContentChunk::new(ContentBlock::from(text)),
    ))
}
