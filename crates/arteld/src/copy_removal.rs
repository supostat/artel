pub enum CopyRemoval {
    Removed { checkpoint: Option<String> },
    Kept { reason: String },
}
