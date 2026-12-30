#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhatWasAccepted {
    Known,
    Lost { reason: String },
    NotRecorded,
}
