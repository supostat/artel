const MILLISECONDS_IN_A_SECOND: u64 = 1_000;
const MILLISECONDS_IN_A_MINUTE: u64 = 60 * MILLISECONDS_IN_A_SECOND;
const MILLISECONDS_IN_AN_HOUR: u64 = 60 * MILLISECONDS_IN_A_MINUTE;

pub(super) const EXPECTED_TIME_LIMIT: &str =
    "a whole number from 1 with the unit ms, s, m or h, such as \"15m\"";

pub(super) fn milliseconds_of(time_limit: &str) -> Option<u64> {
    let end_of_the_number = time_limit.find(|character: char| !character.is_ascii_digit())?;
    let (number, unit) = time_limit.split_at(end_of_the_number);
    let milliseconds_in_the_unit = match unit {
        "ms" => 1,
        "s" => MILLISECONDS_IN_A_SECOND,
        "m" => MILLISECONDS_IN_A_MINUTE,
        "h" => MILLISECONDS_IN_AN_HOUR,
        _ => return None,
    };
    number
        .parse::<u64>()
        .ok()
        .filter(|number| *number > 0)?
        .checked_mul(milliseconds_in_the_unit)
}
