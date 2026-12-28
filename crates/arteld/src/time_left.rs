use std::time::Duration;

use jiff::Timestamp;

pub fn time_left_until(moment: Timestamp) -> Duration {
    Duration::try_from(moment.duration_since(Timestamp::now())).unwrap_or(Duration::ZERO)
}
