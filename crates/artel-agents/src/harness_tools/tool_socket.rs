use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::task::{JoinHandle, JoinSet};

use super::{PendingToolCall, ToolAnswer, ToolRequest, ToolSocketNews};

const OPEN_TO_THE_OWNER_ONLY: u32 = 0o600;

#[derive(Debug)]
pub struct ToolSocket {
    path: PathBuf,
    news: UnboundedReceiver<ToolSocketNews>,
    accepting_bridges: JoinHandle<()>,
}

impl ToolSocket {
    pub fn bind(path: &Path) -> io::Result<Self> {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(absent) if absent.kind() == io::ErrorKind::NotFound => {}
            Err(failure) => return Err(failure),
        }
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, Permissions::from_mode(OPEN_TO_THE_OWNER_ONLY))?;
        let (report, news) = mpsc::unbounded_channel();
        Ok(Self {
            path: path.to_owned(),
            news,
            accepting_bridges: tokio::spawn(accept_bridges(listener, report)),
        })
    }

    pub async fn next(&mut self) -> ToolSocketNews {
        match self.news.recv().await {
            Some(news) => news,
            None => std::future::pending().await,
        }
    }
}

impl Drop for ToolSocket {
    fn drop(&mut self) {
        self.accepting_bridges.abort();
        let _socket_file_may_be_gone_already = fs::remove_file(&self.path);
    }
}

async fn accept_bridges(listener: UnixListener, report: UnboundedSender<ToolSocketNews>) {
    let mut bridges = JoinSet::new();
    let mut a_bridge_has_connected = false;
    while let Ok((bridge, _address_of_the_bridge)) = listener.accept().await {
        if !a_bridge_has_connected {
            a_bridge_has_connected = true;
            if report.send(ToolSocketNews::BridgeConnected).is_err() {
                return;
            }
        }
        bridges.spawn(pass_calls(bridge, report.clone()));
    }
}

async fn pass_calls(bridge: UnixStream, report: UnboundedSender<ToolSocketNews>) {
    let (from_the_bridge, mut to_the_bridge) = bridge.into_split();
    let mut lines = BufReader::new(from_the_bridge).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let answer = match serde_json::from_str::<ToolRequest>(&line) {
            Ok(request) => {
                let (answer_to_the_bridge, answered) = oneshot::channel();
                let call = PendingToolCall {
                    request,
                    answer_to_the_bridge,
                };
                if report.send(ToolSocketNews::Called(call)).is_err() {
                    return;
                }
                match answered.await {
                    Ok(answer) => answer,
                    Err(_the_session_is_gone) => return,
                }
            }
            Err(mismatch) => {
                ToolAnswer::refused(format!("the harness cannot read the call: {mismatch}"))
            }
        };
        let Ok(mut answer_line) = serde_json::to_string(&answer) else {
            return;
        };
        answer_line.push('\n');
        if to_the_bridge
            .write_all(answer_line.as_bytes())
            .await
            .is_err()
        {
            return;
        }
    }
}
