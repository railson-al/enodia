//! Vault: key hierarchy, unlocking, record sealing and backups (ADR-003).

pub mod backup;
mod crypto;
mod keystore;
mod vault;

pub use crypto::{KdfParams, SecretKey, open, random_bytes, seal};
pub use keystore::{KeyStore, OsKeyStore};
pub use vault::{Slot, Vault, VaultHeader};
