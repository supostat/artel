use artel_core::settings::CopyTerm;
use artel_proto::TaskAddress;
use jiff::Timestamp;

pub struct DatedCopy {
    pub task: TaskAddress,
    pub term: CopyTerm,
    pub removal_date: Timestamp,
}
