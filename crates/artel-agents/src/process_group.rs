use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rustix::io::retry_on_intr;
use rustix::process::{Pid, WaitId, WaitIdOptions, WaitIdStatus, waitid};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr};
use tokio::task::JoinHandle;

use super::end_of_the_keeper::EndOfTheKeeper;
use super::noted_keeper::NotedKeeper;
use super::stopped_group::StoppedGroup;
use super::suspended_tree::SuspendedTree;

const KEPT_BYTES_OF_STDERR: usize = 8 * 1024;
const WAIT_FOR_THE_END_OF_STDERR: Duration = Duration::from_secs(2);
const TIME_BETWEEN_LOOKS_AT_THE_KEEPER: Duration = Duration::from_millis(500);
const PAUSE_BEFORE_THE_END_OF_A_STOPPED_KEEPER: Duration = Duration::from_millis(1);

pub(crate) struct ProcessGroup {
    leader: Pid,
    child: Child,
    noted_keeper: Option<NotedKeeper>,
    has_been_ended: bool,
    keeper_was_lost: bool,
    tail_of_stderr: Arc<Mutex<Vec<u8>>>,
    reading_of_stderr: JoinHandle<()>,
}

impl ProcessGroup {
    pub(crate) fn led_by(
        leader: Pid,
        child: Child,
        stderr: ChildStderr,
        noted_keeper: Option<NotedKeeper>,
    ) -> Self {
        let tail_of_stderr = Arc::new(Mutex::new(Vec::new()));
        let reading_of_stderr = tokio::spawn(keep_the_tail(stderr, Arc::clone(&tail_of_stderr)));
        Self {
            leader,
            child,
            noted_keeper,
            has_been_ended: false,
            keeper_was_lost: false,
            tail_of_stderr,
            reading_of_stderr,
        }
    }

    pub(crate) fn leader_has_ended(&self) -> bool {
        !matches!(self.end_of_the_leader(), Ok(None))
    }

    pub(crate) async fn loss_of_the_keeper(&self) {
        while !self.somebody_else_ended_the_keeper() {
            tokio::time::sleep(TIME_BETWEEN_LOOKS_AT_THE_KEEPER).await;
        }
    }

    pub(crate) fn keeper_was_lost(&self) -> bool {
        self.keeper_was_lost
    }

    pub(crate) fn end(&mut self) {
        if self.has_been_ended {
            return;
        }
        self.has_been_ended = true;
        let tree = SuspendedTree::led_by(self.leader);
        tree.kill_all_but_the_leader();
        self.wait_until_the_leader_has_stopped_or_ended();
        let keeper_is_lost = self.somebody_else_ended_the_keeper();
        tree.kill();
        self.wait_until_the_leader_has_ended();
        let Some(noted_keeper) = self.noted_keeper.take() else {
            return;
        };
        self.keeper_was_lost = keeper_is_lost;
        if keeper_is_lost {
            noted_keeper.tell_that_it_is_lost();
        } else {
            noted_keeper.forget();
        }
    }

    fn somebody_else_ended_the_keeper(&self) -> bool {
        let Some(noted_keeper) = &self.noted_keeper else {
            return false;
        };
        let Ok(Some(end)) = self.end_of_the_leader() else {
            return false;
        };
        end.terminating_signal().is_some() || noted_keeper.is_still_noted()
    }

    fn end_of_the_leader(&self) -> rustix::io::Result<Option<WaitIdStatus>> {
        let state = self.state_of_the_leader(WaitIdOptions::EXITED | WaitIdOptions::NOHANG)?;
        Ok(state.filter(|state| !state.stopped()))
    }

    fn wait_until_the_leader_has_stopped_or_ended(&self) {
        let _the_leader_may_be_reaped_already =
            self.state_of_the_leader(WaitIdOptions::STOPPED | WaitIdOptions::EXITED);
    }

    fn wait_until_the_leader_has_ended(&self) {
        while let Ok(Some(state)) = self.state_of_the_leader(WaitIdOptions::EXITED)
            && state.stopped()
        {
            thread::sleep(PAUSE_BEFORE_THE_END_OF_A_STOPPED_KEEPER);
        }
    }

    fn state_of_the_leader(
        &self,
        awaited: WaitIdOptions,
    ) -> rustix::io::Result<Option<WaitIdStatus>> {
        let without_reaping = awaited | WaitIdOptions::NOWAIT;
        retry_on_intr(|| waitid(WaitId::Pid(self.leader), without_reaping))
    }

    pub(crate) async fn stop(mut self) -> StoppedGroup {
        self.end();
        let exit_of_the_keeper = match self.child.wait().await {
            Ok(exit_of_the_keeper) => exit_of_the_keeper,
            Err(failure) => {
                return StoppedGroup {
                    printed: format!("the process could not be awaited: {failure}"),
                    end_of_the_keeper: EndOfTheKeeper::Ordinary,
                };
            }
        };
        let stderr_ended =
            tokio::time::timeout(WAIT_FOR_THE_END_OF_STDERR, &mut self.reading_of_stderr).await;
        if stderr_ended.is_err() {
            self.reading_of_stderr.abort();
        }
        let gave_up = exit_of_the_keeper.code().is_some_and(|code| code != 0);
        let tail = self
            .tail_of_stderr
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        StoppedGroup {
            printed: String::from_utf8_lossy(&tail).trim().to_owned(),
            end_of_the_keeper: match (self.keeper_was_lost, gave_up) {
                (true, _) => EndOfTheKeeper::Lost,
                (false, true) => EndOfTheKeeper::GaveUp,
                (false, false) => EndOfTheKeeper::Ordinary,
            },
        }
    }
}

impl Drop for ProcessGroup {
    fn drop(&mut self) {
        let leader_is_not_reaped = self.child.id().is_some();
        if leader_is_not_reaped {
            self.end();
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
