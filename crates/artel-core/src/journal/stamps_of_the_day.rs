use super::file_stamp::FileStamp;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct StampsOfTheDay {
    pub(super) ledger: Option<FileStamp>,
    pub(super) day_file: Option<FileStamp>,
}

impl StampsOfTheDay {
    pub(super) fn show_only_the_bytes_written_after(
        &self,
        earlier: Self,
        bytes_of_the_ledger: usize,
        bytes_of_the_day_file: usize,
    ) -> bool {
        grew_by(bytes_of_the_ledger, earlier.ledger, self.ledger)
            && grew_by(bytes_of_the_day_file, earlier.day_file, self.day_file)
    }
}

fn grew_by(written_bytes: usize, earlier: Option<FileStamp>, now: Option<FileStamp>) -> bool {
    let Some(now) = now else {
        return false;
    };
    let earlier_length = earlier.map_or(0, |stamp| stamp.length);
    let is_the_same_file = earlier.is_none_or(|stamp| stamp.inode == now.inode);
    is_the_same_file && now.length == earlier_length + written_bytes as u64
}
