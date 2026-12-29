use artel_core::task::Effect;

pub enum NewWork {
    UndoingOfTheSync { after_event: u64 },
    Effect(Effect),
}
