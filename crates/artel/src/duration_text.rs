const MILLISECONDS_IN_A_SECOND: u64 = 1_000;
const SECONDS_IN_A_MINUTE: u64 = 60;

pub fn duration_text(milliseconds: u64) -> String {
    let seconds = milliseconds / MILLISECONDS_IN_A_SECOND;
    if seconds == 0 {
        return format!("{milliseconds} ms");
    }
    let minutes = seconds / SECONDS_IN_A_MINUTE;
    if minutes == 0 {
        let tenths = milliseconds % MILLISECONDS_IN_A_SECOND / 100;
        return format!("{seconds}.{tenths} s");
    }
    match seconds % SECONDS_IN_A_MINUTE {
        0 => format!("{minutes} min"),
        seconds_left => format!("{minutes} min {seconds_left} s"),
    }
}
