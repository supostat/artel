use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::daemon_error::DaemonError;

pub struct StopSignals {
    terminate: Signal,
    interrupt: Signal,
}

impl StopSignals {
    pub fn listen() -> Result<Self, DaemonError> {
        let heard = |kind| signal(kind).map_err(|source| DaemonError::SignalsNotHeard { source });
        Ok(Self {
            terminate: heard(SignalKind::terminate())?,
            interrupt: heard(SignalKind::interrupt())?,
        })
    }

    pub async fn first(&mut self) {
        tokio::select! {
            _ = self.terminate.recv() => {}
            _ = self.interrupt.recv() => {}
        }
    }
}
