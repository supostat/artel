use std::cell::Cell;
use std::fs::File;
use std::path::Path;

const NICENESS_AMONG_THOSE_ON_THEIR_OWN: i32 = 6;
const NICENESS_AMONG_THOSE_THAT_LEAVE_NO_PROCESS: i32 = NICENESS_AMONG_THOSE_ON_THEIR_OWN + 1;
const TURN_OF_THOSE_ON_THEIR_OWN: &str = "stage-on-its-own.lock";

thread_local! {
    static ADDED_NICENESS: Cell<i32> = const { Cell::new(0) };
}

#[must_use]
pub struct Place {
    _turn: Option<File>,
}

impl Place {
    pub fn on_its_own() -> Self {
        let turn =
            File::create(Path::new(env!("CARGO_TARGET_TMPDIR")).join(TURN_OF_THOSE_ON_THEIR_OWN))
                .unwrap();
        turn.lock().unwrap();
        ADDED_NICENESS.set(NICENESS_AMONG_THOSE_ON_THEIR_OWN);
        Self { _turn: Some(turn) }
    }

    pub fn of_a_test_that_leaves_no_process() -> Self {
        ADDED_NICENESS.set(NICENESS_AMONG_THOSE_THAT_LEAVE_NO_PROCESS);
        Self { _turn: None }
    }

    pub(super) fn added_niceness() -> i32 {
        ADDED_NICENESS.get()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        ADDED_NICENESS.set(0);
    }
}
