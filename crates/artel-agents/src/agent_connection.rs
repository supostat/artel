use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{RequestPermissionRequest, SessionNotification};
use agent_client_protocol::{
    Agent, ByteStreams, Client, Error, on_receive_notification, on_receive_request,
};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender, WeakUnboundedSender};
use tokio::sync::oneshot;
use tokio::task::{JoinError, JoinHandle};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use super::incoming::Incoming;

const CLIENT_NAME: &str = "artel";
const CLOSED_BY_THE_AGENT: &str = "the agent closed the connection";

pub(crate) struct AgentConnection {
    pub(crate) connection: ConnectionTo<Agent>,
    incoming: UnboundedReceiver<Incoming>,
    report: WeakUnboundedSender<Incoming>,
    driver: JoinHandle<Result<(), Error>>,
    keeps_the_driver_running: Option<oneshot::Sender<()>>,
    closing_reason: Option<String>,
}

impl AgentConnection {
    pub(crate) async fn over(
        to_agent: ChildStdin,
        from_agent: ChildStdout,
    ) -> Result<Self, String> {
        let (report_of_updates, incoming) = mpsc::unbounded_channel();
        let report = report_of_updates.downgrade();
        let report_of_requests = report_of_updates.clone();
        let (hand_over, handed_over) = oneshot::channel();
        let (keeps_the_driver_running, released) = oneshot::channel::<()>();
        let driver = tokio::spawn(async move {
            Client
                .v1()
                .name(CLIENT_NAME)
                .on_receive_notification(
                    async move |notification: SessionNotification, _connection| {
                        Incoming::Update(notification).deliver(&report_of_updates)
                    },
                    on_receive_notification!(),
                )
                .on_receive_request(
                    async move |request: RequestPermissionRequest, responder, _connection| {
                        Incoming::PermissionRequest { request, responder }
                            .deliver(&report_of_requests)
                    },
                    on_receive_request!(),
                )
                .connect_with(
                    ByteStreams::new(to_agent.compat_write(), from_agent.compat()),
                    async move |connection: ConnectionTo<Agent>| {
                        if hand_over.send(connection.clone()).is_ok() {
                            tokio::select! {
                                _ = released => {}
                                () = connection.incoming_closed() => {}
                            }
                        }
                        Ok(())
                    },
                )
                .await
        });
        let connection = match handed_over.await {
            Ok(connection) => connection,
            Err(_) => return Err(reason_of(driver.await)),
        };
        Ok(Self {
            connection,
            incoming,
            report,
            driver,
            keeps_the_driver_running: Some(keeps_the_driver_running),
            closing_reason: None,
        })
    }

    pub(crate) async fn next(&mut self) -> Option<Incoming> {
        self.incoming.recv().await
    }

    pub(crate) fn next_already_told(&mut self) -> Option<Incoming> {
        self.incoming.try_recv().ok()
    }

    pub(crate) fn reporter(&self) -> Option<UnboundedSender<Incoming>> {
        self.report.upgrade()
    }

    pub(crate) async fn closing_reason(&mut self) -> String {
        if let Some(reason) = &self.closing_reason {
            return reason.clone();
        }
        self.keeps_the_driver_running = None;
        let reason = reason_of((&mut self.driver).await);
        self.closing_reason = Some(reason.clone());
        reason
    }
}

fn reason_of(driver_outcome: Result<Result<(), Error>, JoinError>) -> String {
    match driver_outcome {
        Ok(Ok(())) => CLOSED_BY_THE_AGENT.to_owned(),
        Ok(Err(failure)) => failure.to_string(),
        Err(stopped) => stopped.to_string(),
    }
}
