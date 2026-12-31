use std::sync::Arc;

use artel_core::daemon_record::KeeperNote;

#[derive(Clone)]
pub struct LostKeepers {
    listener: Arc<dyn Fn(KeeperNote) + Send + Sync>,
}

impl LostKeepers {
    pub fn told_to(listener: impl Fn(KeeperNote) + Send + Sync + 'static) -> Self {
        Self {
            listener: Arc::new(listener),
        }
    }

    pub(crate) fn tell(&self, note: KeeperNote) {
        (self.listener)(note);
    }
}
