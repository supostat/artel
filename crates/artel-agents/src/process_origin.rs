use super::LaunchOwner;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessOrigin {
    Launched(LaunchOwner),
    NamedAfterAnAgent { agent: String },
    StartedByArteld,
    Unidentified,
    OutsideArtel,
}
