use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

pub(super) fn day_to_write_on(time: Timestamp, last_day: Option<Date>) -> Date {
    let utc_day = TimeZone::UTC.to_datetime(time).date();
    last_day.map_or(utc_day, |last_day| utc_day.max(last_day))
}
