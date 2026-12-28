use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rustix::io::retry_on_intr;
use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr};
use tokio::task::JoinHandle;

use super::process_tree::end_process_tree;
use super::stopped_group::StoppedGroup;

const KEPT_BYTES_OF_STDERR: usize = 8 * 1024;
const WAIT_FOR_THE_END_OF_STDERR: Duration = Duration::from_secs(2);

pub(crate) struct ProcessGroup {
    leader: Pid,
    child: Child,
    tail_of_stderr: Arc<Mutex<Vec<u8>>>,
    reading_of_stderr: JoinHandle<()>,
}

impl ProcessGroup {
    pub(crate) fn led_by(leader: Pid, child: Child, stderr: ChildStderr) -> Self {
        let tail_of_stderr = Arc::new(Mutex::new(Vec::new()));
        let reading_of_stderr = tokio::spawn(keep_the_tail(stderr, Arc::clone(&tail_of_stderr)));
        Self {
            leader,
            child,
            tail_of_stderr,
            reading_of_stderr,
        }
    }

    pub(crate) fn leader_has_ended(&self) -> bool {
        let look_without_reaping =
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        !matches!(
            waitid(WaitId::Pid(self.leader), look_without_reaping),
            Ok(None)
        )
    }

    pub(crate) fn end(&self) {
        end_process_tree(self.leader);
    }

    fn wait_until_the_leader_can_be_reaped(&self) {
        let wait_without_reaping = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
        let _the_leader_may_be_reaped_already =
            retry_on_intr(|| waitid(WaitId::Pid(self.leader), wait_without_reaping));
    }

    pub(crate) async fn stop(mut self) -> StoppedGroup {
        end_process_tree(self.leader);
        let exit_of_the_keeper = match self.child.wait().await {
            Ok(exit_of_the_keeper) => exit_of_the_keeper,
            Err(failure) => {
                return StoppedGroup {
                    printed: format!("the process could not be awaited: {failure}"),
                    keeper_gave_up: false,
                };
            }
        };
        let stderr_ended =
            tokio::time::timeout(WAIT_FOR_THE_END_OF_STDERR, &mut self.reading_of_stderr).await;
        if stderr_ended.is_err() {
            self.reading_of_stderr.abort();
        }
        let tail = self
            .tail_of_stderr
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        StoppedGroup {
            printed: String::from_utf8_lossy(&tail).trim().to_owned(),
            keeper_gave_up: exit_of_the_keeper.code().is_some_and(|code| code != 0),
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let leader_is_not_reaped = self.child.id().is_some();
        if leader_is_not_reaped {
            end_process_tree(self.leader);
            self.wait_until_the_leader_can_be_reaped();
        }
    }
}

async fn keep_the_tail(mut stderr: ChildStderr, tail: Arc<Mutex<Vec<u8>>>) {
    let mut chunk = [0_u8; 4096];
    while let Ok(read) = stderr.read(&mut chunk).await {
        if read == 0 {
            return;
        }
        let mut kept = tail.lock().unwrap_or_else(PoisonError::into_inner);
        kept.extend_from_slice(&chunk[..read]);
        let excess = kept.len().saturating_sub(KEPT_BYTES_OF_STDERR);
        kept.drain(..excess);
    }
}
