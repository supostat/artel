use serde::{Deserialize, Serialize};

use crate::MessageDelivery;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedMessage {
    pub number: u64,
    pub delivery: MessageDelivery,
    pub text: String,
}
