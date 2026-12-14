use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A host key the user explicitly trusted for `address:port`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownHost {
    pub id: Uuid,
    pub address: String,
    pub port: u16,
    pub algorithm: String,
    pub fingerprint: String,
    pub public_key: String,
}

impl KnownHost {
    /// Stable identifier so that two devices trusting the same endpoint edit
    /// the same record and a disagreement surfaces as a conflict.
    pub fn id_for(address: &str, port: u16) -> Uuid {
        Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            format!("enodia:known-host:{}:{port}", address.to_lowercase()).as_bytes(),
        )
    }
}
