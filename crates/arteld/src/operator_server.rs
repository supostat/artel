use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::{Instant, sleep_until};

use crate::daemon::Daemon;
use crate::operator_socket::OperatorSocket;
use crate::readiness_progress::ReadinessProgress;
use crate::stop_signals::StopSignals;
use crate::work_report::WorkReport;

enum FromClient {
    Line { connection: u64, line: String },
    Left { connection: u64 },
}

pub async fn serve(
    socket: OperatorSocket,
    mut daemon: Daemon,
    mut received_reports: UnboundedReceiver<WorkReport>,
    mut received_readiness_progress: UnboundedReceiver<ReadinessProgress>,
    mut stop_signals: StopSignals,
) {
    let (from_clients, mut received_from_clients) = mpsc::unbounded_channel();
    let mut last_connection = 0;
    loop {
        tokio::task::block_in_place(|| daemon.put_in_order_what_reading_noticed_in_the_journals());
        tokio::select! {
            () = stop_signals.first() => {
                tokio::task::block_in_place(|| {
                    daemon.look_at_the_files_before_the_stop();
                    daemon.put_every_day_of_the_journals_in_order();
                });
                return;
            }
            accepted = socket.accept() => match accepted {
                Ok(stream) => {
                    last_connection += 1;
                    tokio::task::block_in_place(|| {
                        attach(&mut daemon, last_connection, stream, from_clients.clone());
                    });
                }
                Err(source) => eprintln!("arteld: a client could not be accepted: {source}"),
            },
            Some(from_client) = received_from_clients.recv() => match from_client {
                FromClient::Line { connection, line } => {
                    tokio::task::block_in_place(|| daemon.receive_line(connection, &line));
                }
                FromClient::Left { connection } => daemon.close_connection(connection),
            },
            Some(report) = received_reports.recv() => {
                tokio::task::block_in_place(|| daemon.take_report(report));
            }
            Some(progress) = received_readiness_progress.recv() => {
                tokio::task::block_in_place(|| daemon.take_readiness_progress(progress));
            }
            () = sleep_until(daemon.next_look_at_the_files()) => {
                tokio::task::block_in_place(|| daemon.look_at_the_files_in_time());
            }
            () = arrival_of(daemon.next_look_at_the_copy_terms()) => {
                tokio::task::block_in_place(|| daemon.look_at_the_copy_terms());
            }
        }
    }
}

async fn arrival_of(moment: Option<Instant>) {
    match moment {
        Some(moment) => sleep_until(moment).await,
        None => std::future::pending().await,
    }
}

fn attach(
    daemon: &mut Daemon,
    connection: u64,
    stream: UnixStream,
    from_clients: UnboundedSender<FromClient>,
) {
    let pid_of_the_client = pid_on_the_other_end_of(&stream);
    let (from_the_client, to_the_client) = stream.into_split();
    let (lines_to_the_client, queued_lines) = mpsc::unbounded_channel();
    daemon.open_connection(connection, pid_of_the_client, lines_to_the_client);
    tokio::spawn(read_lines(connection, from_the_client, from_clients));
    tokio::spawn(write_lines(to_the_client, queued_lines));
}

fn pid_on_the_other_end_of(stream: &UnixStream) -> Option<u32> {
    let credentials = stream.peer_cred().ok()?;
    u32::try_from(credentials.pid()?).ok()
}

async fn read_lines(
    connection: u64,
    from_the_client: OwnedReadHalf,
    from_clients: UnboundedSender<FromClient>,
) {
    let mut lines = BufReader::new(from_the_client).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if from_clients
            .send(FromClient::Line { connection, line })
            .is_err()
        {
            return;
        }
    }
    let _daemon_may_be_stopping = from_clients.send(FromClient::Left { connection });
}

async fn write_lines(
    mut to_the_client: OwnedWriteHalf,
    mut queued_lines: UnboundedReceiver<String>,
) {
    while let Some(mut line) = queued_lines.recv().await {
        line.push('\n');
        if to_the_client.write_all(line.as_bytes()).await.is_err() {
            return;
        }
    }
}
