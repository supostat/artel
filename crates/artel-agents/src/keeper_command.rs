use std::path::PathBuf;

use artel_core::daemon_record::KeeperNotes;

use super::LostKeepers;

#[derive(Clone)]
pub struct KeeperCommand {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub notes: KeeperNotes,
    pub lost_keepers: LostKeepers,
}
