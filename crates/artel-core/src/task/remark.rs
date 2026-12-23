use super::RemarkPlace;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    pub text: String,
    pub place: Option<RemarkPlace>,
}
