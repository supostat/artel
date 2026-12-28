use std::future;
use std::mem;
use std::time::Duration;

use tokio::time::Instant;

const SILENCE_THAT_ENDS_A_MESSAGE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct UnfinishedMessage {
    text: String,
    last_part_at: Option<Instant>,
}

impl UnfinishedMessage {
    pub(crate) fn add(&mut self, part: &str) {
        self.text.push_str(part);
        self.last_part_at = Some(Instant::now());
    }

    pub(crate) fn take(&mut self) -> Option<String> {
        self.last_part_at = None;
        Some(mem::take(&mut self.text)).filter(|text| !text.is_empty())
    }

    pub(crate) async fn ended_by_silence(&self) {
        match self.last_part_at {
            Some(last_part_at) => {
                tokio::time::sleep_until(last_part_at + SILENCE_THAT_ENDS_A_MESSAGE).await;
            }
            None => future::pending().await,
        }
    }
}
