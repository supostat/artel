use artel_proto::PermissionOption;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionRequest {
    pub request: String,
    pub description: String,
    pub options: Vec<PermissionOption>,
}
