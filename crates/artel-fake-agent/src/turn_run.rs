use std::fmt::Display;
use std::fs;
use std::future;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, CurrentModeUpdate, Diff, PermissionOption,
    RequestPermissionOutcome, RequestPermissionRequest, SessionId, SessionNotification,
    SessionUpdate, StopReason, ToolCall, ToolCallContent, ToolCallLocation, ToolCallStatus,
    ToolCallUpdate, ToolCallUpdateFields, ToolKind,
};
use agent_client_protocol::{Client, Error, ErrorCode};
use tokio::process::Command;
use tokio::sync::watch;

use super::ScenarioState;
use super::action::Action;
use super::exit_line::ExitLine;
use super::tool_servers::{ToolServers, text_of};

pub(crate) struct TurnRun {
    pub(crate) connection: ConnectionTo<Client>,
    pub(crate) state: Arc<ScenarioState>,
    pub(crate) session: SessionId,
    pub(crate) directory: PathBuf,
    pub(crate) tool_servers: Arc<ToolServers>,
    pub(crate) number: u64,
    pub(crate) cancellation: watch::Receiver<bool>,
}

impl TurnRun {
    pub(crate) async fn play(&mut self, actions: &[Action]) -> Result<StopReason, Error> {
        for (index, action) in actions.iter().enumerate() {
            let position = index + 1;
            match action {
                Action::LateUpdate(text) => {
                    self.cancelled().await;
                    self.say(text)?;
                }
                Action::Hang => future::pending::<()>().await,
                _ if self.is_cancelled() => {}
                Action::Message(text) => self.say(text)?,
                Action::TakeMode(mode) => self.update(SessionUpdate::CurrentModeUpdate(
                    CurrentModeUpdate::new(mode.clone()),
                ))?,
                Action::ToolCall {
                    id,
                    title,
                    kind,
                    status,
                } => self.update(SessionUpdate::ToolCall(
                    ToolCall::new(id.clone(), title.clone())
                        .kind(*kind)
                        .status(*status),
                ))?,
                Action::ToolCallUpdate {
                    id,
                    title,
                    status,
                    output,
                } => self.update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                    id.clone(),
                    ToolCallUpdateFields::new()
                        .title(title.clone())
                        .status(*status)
                        .content(output.as_ref().map(|output| {
                            vec![ToolCallContent::from(ContentBlock::from(output.as_str()))]
                        })),
                )))?,
                Action::WriteFile { path, content } => self.write_file(position, path, content)?,
                Action::Run(command) => self.run(position, command).await?,
                Action::RequestPermission {
                    id,
                    title,
                    kind,
                    paths,
                    options,
                } => {
                    self.request_permission(id, title, *kind, paths, options)
                        .await?;
                }
                Action::Sleep(duration) => {
                    tokio::select! {
                        () = tokio::time::sleep(*duration) => {}
                        () = self.cancelled() => {}
                    }
                }
                Action::Hold => self.cancelled().await,
                Action::HarnessTool { tool, arguments } => {
                    let result = self.tool_servers.call(tool, arguments).await?;
                    let outcome = if result.is_error == Some(true) {
                        "refused"
                    } else {
                        "answered"
                    };
                    self.say(&format!("tool {tool} {outcome}: {}", text_of(&result)))?;
                }
                Action::Fail {
                    code,
                    message,
                    error_kind,
                } => {
                    return Err(Error::new(*code, message.clone()).data(
                        error_kind
                            .as_ref()
                            .map(|kind| serde_json::json!({ "errorKind": kind })),
                    ));
                }
                Action::Exit(code) => {
                    self.connection
                        .send_notification(ExitLine::notification(*code)?)?;
                    future::pending::<()>().await;
                }
            }
        }
        Ok(if self.is_cancelled() {
            StopReason::Cancelled
        } else {
            StopReason::EndTurn
        })
    }

    fn is_cancelled(&self) -> bool {
        *self.cancellation.borrow()
    }

    async fn cancelled(&mut self) {
        if self
            .cancellation
            .wait_for(|cancelled| *cancelled)
            .await
            .is_err()
        {
            future::pending::<()>().await;
        }
    }

    fn say(&self, text: &str) -> Result<(), Error> {
        self.update(SessionUpdate::AgentMessageChunk(ContentChunk::new(
            ContentBlock::from(text),
        )))
    }

    fn update(&self, update: SessionUpdate) -> Result<(), Error> {
        self.state
            .remember(&self.session, &update)
            .map_err(failure_of("session history"))?;
        self.connection
            .send_notification(SessionNotification::new(self.session.clone(), update))
    }

    fn write_file(&self, position: usize, path: &Path, content: &str) -> Result<(), Error> {
        let file = self.directory.join(path);
        let previous = match fs::read_to_string(&file) {
            Ok(text) => Some(text),
            Err(absent) if absent.kind() == io::ErrorKind::NotFound => None,
            Err(failure) => return Err(failure_of(file.display())(failure)),
        };
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(failure_of(parent.display()))?;
        }
        fs::write(&file, content).map_err(failure_of(file.display()))?;
        self.update(SessionUpdate::ToolCall(
            ToolCall::new(
                format!("write-{}-{position}", self.number),
                format!("Write {}", path.display()),
            )
            .kind(ToolKind::Edit)
            .status(ToolCallStatus::Completed)
            .content(vec![ToolCallContent::from(
                Diff::new(file.clone(), content).old_text(previous),
            )])
            .locations(vec![ToolCallLocation::new(file)]),
        ))
    }

    async fn run(&self, position: usize, command: &str) -> Result<(), Error> {
        let output = Command::new("sh")
            .arg("-c")
            .arg(command)
            .current_dir(&self.directory)
            .stdin(Stdio::null())
            .output()
            .await
            .map_err(failure_of(command))?;
        let mut printed = String::from_utf8_lossy(&output.stdout).into_owned();
        printed.push_str(&String::from_utf8_lossy(&output.stderr));
        self.update(SessionUpdate::ToolCall(
            ToolCall::new(format!("run-{}-{position}", self.number), command)
                .kind(ToolKind::Execute)
                .status(if output.status.success() {
                    ToolCallStatus::Completed
                } else {
                    ToolCallStatus::Failed
                })
                .content(vec![ToolCallContent::from(ContentBlock::from(printed))])
                .raw_output(serde_json::json!({ "exit_code": output.status.code() })),
        ))
    }

    async fn request_permission(
        &mut self,
        id: &str,
        title: &str,
        kind: ToolKind,
        paths: &[PathBuf],
        options: &[PermissionOption],
    ) -> Result<(), Error> {
        let files: Vec<PathBuf> = paths.iter().map(|path| self.directory.join(path)).collect();
        let tool_call = ToolCallUpdateFields::new()
            .title(title.to_owned())
            .kind(kind)
            .status(ToolCallStatus::Pending)
            .locations(files.iter().map(ToolCallLocation::new).collect::<Vec<_>>())
            .content(
                files
                    .iter()
                    .filter(|_| kind == ToolKind::Edit)
                    .map(|file| ToolCallContent::from(Diff::new(file, "")))
                    .collect::<Vec<_>>(),
            );
        let response = self
            .connection
            .send_request(RequestPermissionRequest::new(
                self.session.clone(),
                ToolCallUpdate::new(id.to_owned(), tool_call),
                options.to_vec(),
            ))
            .block_task()
            .await?;
        match response.outcome {
            RequestPermissionOutcome::Selected(selected) => {
                self.say(&format!("permission {id}: {}", selected.option_id.0))
            }
            RequestPermissionOutcome::Cancelled => {
                self.say(&format!("permission {id}: cancelled"))?;
                self.cancelled().await;
                Ok(())
            }
            unrecognized => Err(Error::new(
                ErrorCode::INTERNAL_ERROR,
                format!("permission {id} got an outcome of an unknown kind: {unrecognized:?}"),
            )),
        }
    }
}

pub(crate) fn failure_of<Failure: Display>(subject: impl Display) -> impl FnOnce(Failure) -> Error {
    move |failure| Error::new(ErrorCode::INTERNAL_ERROR, format!("{subject}: {failure}"))
}
