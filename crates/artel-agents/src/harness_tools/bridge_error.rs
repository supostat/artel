#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("the bridge of harness tools could not serve MCP on its standard streams: {failure}")]
    NotServed { failure: String },
    #[error("the bridge of harness tools stopped abnormally: {failure}")]
    Stopped { failure: String },
}
