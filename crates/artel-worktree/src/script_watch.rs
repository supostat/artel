pub trait ScriptWatch {
    fn stop_is_requested(&self) -> bool;
    fn time_is_up(&self) -> bool;
    fn command_started(&self, shell: u32);
    fn command_ended(&self);
}
