use std::io;
use std::process::{Child, Command};

pub trait ScriptWatch {
    fn stop_is_requested(&self) -> bool;
    fn time_is_up(&self) -> bool;
    fn start_command(&self, command: Command) -> io::Result<Child>;
    fn command_ended(&self);
}
