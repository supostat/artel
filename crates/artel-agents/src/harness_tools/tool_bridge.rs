use std::io;
use std::path::{Path, PathBuf};

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler, ServiceExt};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::Mutex;

use super::{BridgeError, HarnessTool, ToolAnswer, ToolRequest};

const SERVER_NAME: &str = "artel";
const INSTRUCTIONS: &str = "Signals of the agent to the Artel harness that runs the task: \
                            `step_done` when the step is done, `ask` for a question to the \
                            human, `blocked` when the step cannot go on.";

pub struct ToolBridge {
    socket: PathBuf,
    link_with_the_session: Mutex<Option<LinkWithTheSession>>,
}

struct LinkWithTheSession {
    answers: Lines<BufReader<OwnedReadHalf>>,
    calls: OwnedWriteHalf,
}

impl ToolBridge {
    pub async fn serve_on_stdio(socket: PathBuf) -> Result<(), BridgeError> {
        let link_with_the_session = LinkWithTheSession::over(&socket).await.ok();
        let bridge = Self {
            socket,
            link_with_the_session: Mutex::new(link_with_the_session),
        };
        let served = bridge
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|failure| BridgeError::NotServed {
                failure: failure.to_string(),
            })?;
        served
            .waiting()
            .await
            .map_err(|failure| BridgeError::Stopped {
                failure: failure.to_string(),
            })?;
        Ok(())
    }

    async fn pass(&self, request: &ToolRequest) -> ToolAnswer {
        let mut link_with_the_session = self.link_with_the_session.lock().await;
        let mut link = match link_with_the_session.take() {
            Some(link) => link,
            None => match LinkWithTheSession::over(&self.socket).await {
                Ok(link) => link,
                Err(failure) => {
                    return ToolAnswer::refused(format!(
                        "the harness does not listen on {}: {failure}",
                        self.socket.display()
                    ));
                }
            },
        };
        match link.exchange(request).await {
            Ok(answer) => {
                *link_with_the_session = Some(link);
                answer
            }
            Err(failure) => ToolAnswer::refused(format!(
                "the harness did not answer on {}: {failure}",
                self.socket.display()
            )),
        }
    }
}

impl LinkWithTheSession {
    async fn over(socket: &Path) -> io::Result<Self> {
        let (answers, calls) = UnixStream::connect(socket).await?.into_split();
        Ok(Self {
            answers: BufReader::new(answers).lines(),
            calls,
        })
    }

    async fn exchange(&mut self, request: &ToolRequest) -> io::Result<ToolAnswer> {
        let mut call_line = serde_json::to_string(request)?;
        call_line.push('\n');
        self.calls.write_all(call_line.as_bytes()).await?;
        let Some(answer_line) = self.answers.next_line().await? else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the session closed its socket",
            ));
        };
        Ok(serde_json::from_str(&answer_line)?)
    }
}

impl ServerHandler for ToolBridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER_NAME, env!("CARGO_PKG_VERSION")))
            .with_instructions(INSTRUCTIONS)
    }

    async fn list_tools(
        &self,
        _page: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(
            HarnessTool::ALL
                .into_iter()
                .map(|tool| Tool::new(tool.name(), tool.description(), tool.input_schema()))
                .collect(),
        ))
    }

    async fn call_tool(
        &self,
        call: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let request = ToolRequest {
            tool: call.name.into_owned(),
            arguments: call.arguments.unwrap_or_default(),
        };
        let ToolAnswer { text, is_error } = if HarnessTool::named(&request.tool).is_some() {
            self.pass(&request).await
        } else {
            ToolAnswer::refused(HarnessTool::refusal_of_unknown(&request.tool))
        };
        let content = vec![ContentBlock::text(text)];
        Ok(if is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        }
        .into())
    }
}
