use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::{Error, ErrorCode};
use rmcp::model::{CallToolRequestParams, CallToolResult, ContentBlock};
use rmcp::service::RunningService;
use rmcp::transport::TokioChildProcess;
use rmcp::{RoleClient, ServiceExt};
use serde_json::{Map, Value};
use tokio::process::Command;

use super::turn_run::failure_of;

pub(crate) struct ToolServers {
    running: Vec<RunningService<RoleClient, ()>>,
}

impl ToolServers {
    pub(crate) fn none() -> Self {
        Self {
            running: Vec::new(),
        }
    }

    pub(crate) async fn started(servers: &[McpServer]) -> Result<Self, Error> {
        let mut running = Vec::new();
        for server in servers {
            let McpServer::Stdio(server) = server else {
                return Err(Error::new(
                    ErrorCode::INVALID_PARAMS,
                    "only tool servers on stdio can be started",
                ));
            };
            let mut command = Command::new(&server.command);
            command.args(&server.args);
            for variable in &server.env {
                command.env(&variable.name, &variable.value);
            }
            let process = TokioChildProcess::new(command)
                .map_err(failure_of(format!("tool server `{}`", server.name)))?;
            running.push(
                ().serve(process)
                    .await
                    .map_err(failure_of(format!("tool server `{}`", server.name)))?,
            );
        }
        Ok(Self { running })
    }

    pub(crate) async fn call(
        &self,
        tool: &str,
        arguments: &Map<String, Value>,
    ) -> Result<CallToolResult, Error> {
        for server in &self.running {
            let offered = server
                .list_all_tools()
                .await
                .map_err(failure_of("tools/list"))?;
            if offered.iter().any(|offered_tool| offered_tool.name == tool) {
                return server
                    .call_tool(
                        CallToolRequestParams::new(tool.to_owned())
                            .with_arguments(arguments.clone()),
                    )
                    .await
                    .map_err(failure_of(format!("tool `{tool}`")));
            }
        }
        Err(Error::new(
            ErrorCode::INTERNAL_ERROR,
            format!("no tool server of the session offers tool `{tool}`"),
        ))
    }
}

pub(crate) fn text_of(result: &CallToolResult) -> String {
    result
        .content
        .iter()
        .filter_map(ContentBlock::as_text)
        .map(|text| text.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}
