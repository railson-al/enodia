//! Wire contracts shared by devices and the self-hosted server.
//!
//! The server links this crate only for structure and signatures. Nothing here
//! can decrypt content.

pub mod api;
mod envelope;
mod version;

pub use envelope::{Device, Envelope, Epoch, Header, SCHEMA, sign_challenge, verify_challenge};
pub use version::{Relation, VersionVector};

/// Limits every receiver enforces before doing any work.
pub mod limits {
    /// One encrypted record. The largest valid one is a 100 kB snippet.
    pub const ENVELOPE: usize = 512 * 1024;
    pub const BATCH: usize = 200;
    pub const BODY: usize = 6 * 1024 * 1024;
    pub const DEVICES: usize = 64;
}

pub(crate) fn encode<T: serde::Serialize>(value: &T) -> enodia_core::Result<Vec<u8>> {
    postcard::to_stdvec(value)
        .map_err(|_| enodia_core::Error::internal("Could not encode the message."))
}

/// Compact binary form used for envelopes and batches.
pub fn to_bytes<T: serde::Serialize>(value: &T) -> enodia_core::Result<Vec<u8>> {
    encode(value)
}

/// Refuses trailing bytes, so every message has one encoding of its length.
pub fn from_bytes<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> enodia_core::Result<T> {
    let invalid = || enodia_core::Error::invalid("The message could not be read.");
    match postcard::take_from_bytes(bytes) {
        Ok((value, [])) => Ok(value),
        _ => Err(invalid()),
    }
}
