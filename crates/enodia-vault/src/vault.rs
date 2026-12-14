use std::sync::{Arc, RwLock};

use enodia_core::{Error, ErrorCode, Result};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    KeyStore,
    crypto::{KdfParams, SecretKey, open, random_bytes, seal},
};

const MIN_PASSWORD: usize = 8;

/// Public part of the vault: the wrapped master key. Safe to store in clear.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultHeader {
    pub version: u32,
    pub slots: Vec<Slot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Slot {
    Password { kdf: KdfParams, wrapped: Vec<u8> },
    Keychain { entry: String, wrapped: Vec<u8> },
}

impl VaultHeader {
    pub fn has_password(&self) -> bool {
        self.slots
            .iter()
            .any(|s| matches!(s, Slot::Password { .. }))
    }

    pub fn has_keychain(&self) -> bool {
        self.slots
            .iter()
            .any(|s| matches!(s, Slot::Keychain { .. }))
    }
}

struct Keys {
    master: SecretKey,
    records: SecretKey,
}

/// Holds the master key while unlocked. Cheap to clone and share.
#[derive(Clone, Default)]
pub struct Vault {
    keys: Arc<RwLock<Option<Keys>>>,
}

fn password_aad(kdf: &KdfParams) -> Vec<u8> {
    let mut aad = b"enodia/slot/password/v1".to_vec();
    aad.extend(kdf.memory_kib.to_le_bytes());
    aad.extend(kdf.iterations.to_le_bytes());
    aad.extend(kdf.parallelism.to_le_bytes());
    aad.extend(kdf.salt);
    aad
}

fn keychain_aad(entry: &str) -> Vec<u8> {
    [b"enodia/slot/keychain/v1".as_slice(), entry.as_bytes()].concat()
}

fn password_slot(master: &SecretKey, password: &str) -> Result<Slot> {
    if password.chars().count() < MIN_PASSWORD {
        return Err(Error::invalid(format!(
            "Use a master password with at least {MIN_PASSWORD} characters."
        )));
    }
    let kdf = KdfParams::recommended()?;
    let wrapped = seal(
        &kdf.derive(password)?,
        &password_aad(&kdf),
        master.as_bytes(),
    )?;
    Ok(Slot::Password { kdf, wrapped })
}

fn keychain_slot(master: &SecretKey, store: &dyn KeyStore) -> Result<Slot> {
    let id: [u8; 8] = random_bytes()?;
    let entry = format!("vault-{:016x}", u64::from_le_bytes(id));
    let kek = SecretKey::random()?;
    store.set(&entry, kek.as_bytes())?;
    let wrapped = seal(&kek, &keychain_aad(&entry), master.as_bytes())?;
    Ok(Slot::Keychain { entry, wrapped })
}

impl Vault {
    /// Creates a new master key protected by at least one method.
    pub fn create(
        &self,
        password: Option<&str>,
        keystore: Option<&dyn KeyStore>,
    ) -> Result<VaultHeader> {
        let master = SecretKey::random()?;
        let mut slots = Vec::new();
        if let Some(password) = password {
            slots.push(password_slot(&master, password)?);
        }
        if let Some(store) = keystore {
            slots.push(keychain_slot(&master, store)?);
        }
        if slots.is_empty() {
            return Err(Error::invalid("Choose a way to unlock the vault."));
        }
        self.install(master)?;
        Ok(VaultHeader { version: 1, slots })
    }

    pub fn unlock_with_password(&self, header: &VaultHeader, password: &str) -> Result<()> {
        let master = header
            .slots
            .iter()
            .find_map(|slot| match slot {
                Slot::Password { kdf, wrapped } => Some((kdf, wrapped)),
                Slot::Keychain { .. } => None,
            })
            .ok_or_else(|| Error::invalid("This vault has no master password."))
            .and_then(|(kdf, wrapped)| {
                open(&kdf.derive(password)?, &password_aad(kdf), wrapped)
                    .map_err(|_| Error::new(ErrorCode::WrongPassword, "Wrong master password."))
            })?;
        self.install(SecretKey::from_slice(&master)?)
    }

    pub fn unlock_with_keystore(&self, header: &VaultHeader, store: &dyn KeyStore) -> Result<()> {
        let (entry, wrapped) = header
            .slots
            .iter()
            .find_map(|slot| match slot {
                Slot::Keychain { entry, wrapped } => Some((entry, wrapped)),
                Slot::Password { .. } => None,
            })
            .ok_or_else(|| Error::invalid("This vault does not use the system key store."))?;
        let kek = store.get(entry)?.ok_or_else(|| {
            Error::new(
                ErrorCode::VaultUnavailable,
                "The vault key is missing from the system key store. Use your master password or restore a backup.",
            )
        })?;
        let master = open(&SecretKey::from_slice(&kek)?, &keychain_aad(entry), wrapped)?;
        self.install(SecretKey::from_slice(&master)?)
    }

    /// Sets or replaces the master password. Requires an unlocked vault.
    pub fn set_password(&self, header: &mut VaultHeader, password: &str) -> Result<()> {
        let slot = self.with(|keys| password_slot(&keys.master, password))?;
        header.slots.retain(|s| !matches!(s, Slot::Password { .. }));
        header.slots.push(slot);
        Ok(())
    }

    pub fn remove_password(&self, header: &mut VaultHeader) -> Result<()> {
        if !header.has_keychain() {
            return Err(Error::invalid("Enable the system key store first."));
        }
        header.slots.retain(|s| !matches!(s, Slot::Password { .. }));
        Ok(())
    }

    pub fn enable_keystore(&self, header: &mut VaultHeader, store: &dyn KeyStore) -> Result<()> {
        if !header.has_keychain() {
            let slot = self.with(|keys| keychain_slot(&keys.master, store))?;
            header.slots.push(slot);
        }
        Ok(())
    }

    /// Returns the key store entries to delete once the header is saved.
    pub fn disable_keystore(&self, header: &mut VaultHeader) -> Result<Vec<String>> {
        if !header.has_password() {
            return Err(Error::invalid("Set a master password first."));
        }
        let mut removed = Vec::new();
        header.slots.retain(|slot| match slot {
            Slot::Keychain { entry, .. } => {
                removed.push(entry.clone());
                false
            }
            Slot::Password { .. } => true,
        });
        Ok(removed)
    }

    pub fn lock(&self) {
        if let Ok(mut keys) = self.keys.write() {
            *keys = None;
        }
    }

    pub fn is_unlocked(&self) -> bool {
        self.keys.read().is_ok_and(|keys| keys.is_some())
    }

    /// Seals data bound to `context` (kind and id of what is stored).
    pub fn seal(&self, context: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        self.with(|keys| seal(&keys.records, context.as_bytes(), plaintext))
    }

    pub fn open(&self, context: &str, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        self.with(|keys| open(&keys.records, context.as_bytes(), sealed))
    }

    fn install(&self, master: SecretKey) -> Result<()> {
        let records = master.derive("enodia/records/v1")?;
        *self
            .keys
            .write()
            .map_err(|_| Error::internal("Vault state is unavailable."))? =
            Some(Keys { master, records });
        Ok(())
    }

    fn with<T>(&self, f: impl FnOnce(&Keys) -> Result<T>) -> Result<T> {
        let keys = self
            .keys
            .read()
            .map_err(|_| Error::internal("Vault state is unavailable."))?;
        f(keys.as_ref().ok_or_else(Error::locked)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};

    #[derive(Default)]
    struct MemoryStore(Mutex<HashMap<String, Vec<u8>>>);

    impl KeyStore for MemoryStore {
        fn available(&self) -> bool {
            true
        }
        fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .get(name)
                .cloned()
                .map(Zeroizing::new))
        }
        fn set(&self, name: &str, secret: &[u8]) -> Result<()> {
            self.0.lock().unwrap().insert(name.into(), secret.into());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<()> {
            self.0.lock().unwrap().remove(name);
            Ok(())
        }
    }

    #[test]
    fn password_round_trip_and_wrong_password() {
        let vault = Vault::default();
        let header = vault.create(Some("correct horse"), None).unwrap();
        let sealed = vault.seal("host:1", b"secret").unwrap();
        vault.lock();
        assert_eq!(
            vault.open("host:1", &sealed).unwrap_err().code,
            ErrorCode::VaultLocked
        );
        let err = vault
            .unlock_with_password(&header, "wrong horse")
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::WrongPassword);
        assert!(!vault.is_unlocked());
        vault
            .unlock_with_password(&header, "correct horse")
            .unwrap();
        assert_eq!(vault.open("host:1", &sealed).unwrap().as_slice(), b"secret");
    }

    #[test]
    fn ciphertext_is_bound_to_its_context_and_detects_tampering() {
        let vault = Vault::default();
        vault.create(Some("correct horse"), None).unwrap();
        let mut sealed = vault.seal("host:1", b"secret").unwrap();
        assert!(vault.open("host:2", &sealed).is_err());
        *sealed.last_mut().unwrap() ^= 1;
        assert!(vault.open("host:1", &sealed).is_err());
        assert!(vault.open("host:1", b"short").is_err());
    }

    #[test]
    fn unlock_methods_can_be_swapped_but_never_all_removed() {
        let store = MemoryStore::default();
        let vault = Vault::default();
        let mut header = vault.create(None, Some(&store)).unwrap();
        assert!(vault.disable_keystore(&mut header).is_err());
        vault.set_password(&mut header, "correct horse").unwrap();
        for entry in vault.disable_keystore(&mut header).unwrap() {
            store.delete(&entry).unwrap();
        }
        assert!(vault.remove_password(&mut header).is_err());
        vault.lock();
        assert!(vault.unlock_with_keystore(&header, &store).is_err());
        vault
            .unlock_with_password(&header, "correct horse")
            .unwrap();
    }

    #[test]
    fn rejects_weak_setups_and_downgraded_kdf() {
        let vault = Vault::default();
        assert!(vault.create(None, None).is_err());
        assert!(vault.create(Some("short"), None).is_err());
        let mut kdf = KdfParams::recommended().unwrap();
        kdf.memory_kib = 8;
        assert!(kdf.derive("x").is_err());
        kdf.memory_kib = u32::MAX;
        assert!(kdf.derive("x").is_err());
    }
}
