use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

const JSON_RPC_VERSION: &str = "2.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct JsonRpcVersion;

impl Serialize for JsonRpcVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(JSON_RPC_VERSION)
    }
}

impl<'de> Deserialize<'de> for JsonRpcVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let version = String::deserialize(deserializer)?;
        if version == JSON_RPC_VERSION {
            Ok(Self)
        } else {
            Err(D::Error::custom(format!(
                "jsonrpc is {version:?}, the operator channel speaks {JSON_RPC_VERSION:?}"
            )))
        }
    }
}
