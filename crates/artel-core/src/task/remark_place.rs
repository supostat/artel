#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemarkPlace {
    pub file: String,
    pub line: Option<u32>,
}
