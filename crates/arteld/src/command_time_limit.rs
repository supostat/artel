use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandTimeLimit {
    OfEachCommand(Duration),
    OfTheWholeList(Duration),
}
