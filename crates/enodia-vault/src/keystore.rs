use enodia_core::{Error, ErrorCode, Result};
use zeroize::Zeroizing;

/// The operating system's credential store. Calls may block.
pub trait KeyStore: Send + Sync {
    fn available(&self) -> bool;
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>>;
    fn set(&self, name: &str, secret: &[u8]) -> Result<()>;
    fn delete(&self, name: &str) -> Result<()>;
}

/// Keychain (macOS), Credential Manager (Windows), Secret Service (Linux).
pub struct OsKeyStore {
    service: &'static str,
}

impl OsKeyStore {
    pub const fn new(service: &'static str) -> Self {
        Self { service }
    }

    fn entry(&self, name: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(self.service, name).map_err(|_| unavailable())
    }
}

fn unavailable() -> Error {
    Error::new(
        ErrorCode::VaultUnavailable,
        "The system key store is unavailable. Use a master password instead.",
    )
}

impl KeyStore for OsKeyStore {
    fn available(&self) -> bool {
        // Only a real lookup shows whether the service answers.
        self.get("availability-probe").is_ok()
    }

    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        match self.entry(name)?.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(unavailable()),
        }
    }

    fn set(&self, name: &str, secret: &[u8]) -> Result<()> {
        self.entry(name)?
            .set_secret(secret)
            .map_err(|_| unavailable())
    }

    fn delete(&self, name: &str) -> Result<()> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(unavailable()),
        }
    }
}
