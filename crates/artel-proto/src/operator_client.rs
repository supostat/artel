use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::de::DeserializeOwned;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

use crate::{
    ClientError, DaemonFrame, DaemonGreeting, EventFeed, EventsSubscribe, Hello, ListedAgent,
    ListedProject, Operation, PROTOCOL_VERSION, ProjectAdd, Request, Response, Subscription,
};

pub struct OperatorClient {
    lines_of_the_daemon: Lines<BufReader<OwnedReadHalf>>,
    to_the_daemon: OwnedWriteHalf,
    last_request_id: u64,
}

impl OperatorClient {
    pub async fn connect(socket: &Path) -> Result<Self, ClientError> {
        let stream = UnixStream::connect(socket)
            .await
            .map_err(|source| match source.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => {
                    ClientError::DaemonNotRunning {
                        socket: socket.to_owned(),
                    }
                }
                _ => ClientError::Io(source),
            })?;
        let (from_the_daemon, to_the_daemon) = stream.into_split();
        let mut client = Self {
            lines_of_the_daemon: BufReader::new(from_the_daemon).lines(),
            to_the_daemon,
            last_request_id: 0,
        };
        let _greeting: DaemonGreeting = client
            .call(Operation::Hello(Hello {
                protocol_version: PROTOCOL_VERSION,
            }))
            .await?;
        Ok(client)
    }

    pub async fn add_project(
        &mut self,
        name: &str,
        path: &Path,
    ) -> Result<ListedProject, ClientError> {
        self.call(Operation::ProjectAdd(ProjectAdd {
            name: name.to_owned(),
            path: path.to_owned(),
        }))
        .await
    }

    pub async fn list_projects(&mut self) -> Result<Vec<ListedProject>, ClientError> {
        self.call(Operation::ProjectList).await
    }

    pub async fn list_agents(&mut self) -> Result<Vec<ListedAgent>, ClientError> {
        self.call(Operation::AgentList).await
    }

    pub async fn subscribe(
        mut self,
        only_project: Option<String>,
        last_seen_sequence_numbers: BTreeMap<String, u64>,
    ) -> Result<EventFeed, ClientError> {
        let subscription: Subscription = self
            .call(Operation::EventsSubscribe(EventsSubscribe {
                only_project,
                last_seen_sequence_numbers,
            }))
            .await?;
        Ok(EventFeed::new(self, subscription))
    }

    pub(crate) async fn next_frame(&mut self) -> Result<(DaemonFrame, String), ClientError> {
        let line = self
            .lines_of_the_daemon
            .next_line()
            .await?
            .ok_or(ClientError::ConnectionClosed)?;
        Ok((DaemonFrame::from_line(&line)?, line))
    }

    async fn call<Answer: DeserializeOwned>(
        &mut self,
        operation: Operation,
    ) -> Result<Answer, ClientError> {
        self.last_request_id += 1;
        let request = Request {
            id: self.last_request_id,
            operation,
        };
        let mut request_line = request.to_line()?;
        request_line.push('\n');
        self.to_the_daemon
            .write_all(request_line.as_bytes())
            .await?;
        match self.next_frame().await? {
            (
                DaemonFrame::Response(Response {
                    outcome: Err(refusal),
                    ..
                }),
                _,
            ) => Err(ClientError::Refused {
                message: refusal.message,
            }),
            (
                DaemonFrame::Response(Response {
                    id: Some(answered_request_id),
                    outcome: Ok(result),
                }),
                _,
            ) if answered_request_id == request.id => Ok(serde_json::from_value(result)?),
            (_, line) => Err(ClientError::UnexpectedFrame { line }),
        }
    }
}
