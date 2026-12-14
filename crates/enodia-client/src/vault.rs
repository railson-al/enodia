use enodia_core::{Error, Result};
use enodia_storage::Store;
use enodia_vault::{KeyStore, Vault, VaultHeader};
use serde::Serialize;
use zeroize::Zeroizing;

use crate::{Client, ClientEvent};

const SETTING: &str = "vault_header";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultState {
    Uninitialized,
    Locked,
    Unlocked,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultStatus {
    pub state: VaultState,
    pub keychain_available: bool,
    pub has_password: bool,
    pub has_keychain: bool,
}

pub(crate) async fn load_header(store: &Store) -> Result<Option<VaultHeader>> {
    store
        .setting(SETTING)
        .await?
        .map(|bytes| {
            serde_json::from_slice(&bytes)
                .map_err(|_| Error::storage("The vault header is damaged. Restore a backup."))
        })
        .transpose()
}

/// Key derivation and OS key stores block, so they never run on the executor.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Error::internal("The vault operation stopped unexpectedly."))?
}

impl Client {
    pub async fn vault_status(&self) -> Result<VaultStatus> {
        let keystore = self.inner.keystore.clone();
        let keychain_available = blocking(move || Ok(keystore.available())).await?;
        let header = self.inner.header.lock().await;
        Ok(VaultStatus {
            state: match &*header {
                None => VaultState::Uninitialized,
                Some(_) if self.inner.vault.is_unlocked() => VaultState::Unlocked,
                Some(_) => VaultState::Locked,
            },
            keychain_available,
            has_password: header.as_ref().is_some_and(VaultHeader::has_password),
            has_keychain: header.as_ref().is_some_and(VaultHeader::has_keychain),
        })
    }

    pub async fn create_vault(
        &self,
        password: Option<Zeroizing<String>>,
        use_keychain: bool,
    ) -> Result<()> {
        let mut header = self.inner.header.lock().await;
        if header.is_some() {
            return Err(Error::invalid("This profile already has a vault."));
        }
        let (vault, keystore) = (self.inner.vault.clone(), self.inner.keystore.clone());
        let created = blocking(move || {
            let keystore: Option<&dyn KeyStore> = use_keychain.then_some(&*keystore);
            vault.create(password.as_ref().map(|p| p.as_str()), keystore)
        })
        .await?;
        if let Err(error) = self.save_header(&created).await {
            self.inner.vault.lock();
            return Err(error);
        }
        *header = Some(created);
        drop(header);
        self.touch();
        self.emit(ClientEvent::VaultChanged);
        Ok(())
    }

    /// Unlocks with a master password, or with the OS key store when `None`.
    pub async fn unlock_vault(&self, password: Option<Zeroizing<String>>) -> Result<()> {
        let header = self
            .inner
            .header
            .lock()
            .await
            .clone()
            .ok_or_else(|| Error::invalid("This profile has no vault yet."))?;
        let (vault, keystore) = (self.inner.vault.clone(), self.inner.keystore.clone());
        blocking(move || match password {
            Some(password) => vault.unlock_with_password(&header, &password),
            None => vault.unlock_with_keystore(&header, &*keystore),
        })
        .await?;
        self.touch();
        self.emit(ClientEvent::VaultChanged);
        Ok(())
    }

    pub fn lock_vault(&self) {
        self.inner.vault.lock();
        self.inner.sync.forget_server();
        self.stop_node();
        self.pairing_cancel();
        if self.preferences().close_sessions_on_lock {
            self.close_all_sessions();
            self.close_all_files();
        }
        self.emit(ClientEvent::VaultChanged);
    }

    /// Confirms the user is present before a sensitive export. Vaults that
    /// only use the OS key store have nothing to ask for.
    pub(crate) async fn reauthenticate(&self, password: Option<Zeroizing<String>>) -> Result<()> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        let header = self
            .inner
            .header
            .lock()
            .await
            .clone()
            .ok_or_else(Error::locked)?;
        if !header.has_password() {
            return Ok(());
        }
        let password =
            password.ok_or_else(|| Error::invalid("Enter your master password to continue."))?;
        blocking(move || Vault::default().unlock_with_password(&header, &password)).await
    }

    pub async fn set_master_password(
        &self,
        current: Option<Zeroizing<String>>,
        new: Option<Zeroizing<String>>,
    ) -> Result<()> {
        self.reauthenticate(current).await?;
        self.change_header(move |vault, _, header| {
            match new {
                Some(new) => vault.set_password(header, &new)?,
                None => vault.remove_password(header)?,
            }
            Ok(Vec::new())
        })
        .await
    }

    pub async fn set_keychain_unlock(
        &self,
        enabled: bool,
        password: Option<Zeroizing<String>>,
    ) -> Result<()> {
        self.reauthenticate(password).await?;
        self.change_header(move |vault, keystore, header| {
            if enabled {
                vault.enable_keystore(header, keystore)?;
                Ok(Vec::new())
            } else {
                vault.disable_keystore(header)
            }
        })
        .await
    }

    /// Changes unlock methods. Old key store entries are deleted only after
    /// the new header is safely on disk.
    async fn change_header(
        &self,
        change: impl FnOnce(&Vault, &dyn KeyStore, &mut VaultHeader) -> Result<Vec<String>>
        + Send
        + 'static,
    ) -> Result<()> {
        let mut guard = self.inner.header.lock().await;
        let mut header = guard.clone().ok_or_else(Error::locked)?;
        let (vault, keystore) = (self.inner.vault.clone(), self.inner.keystore.clone());
        let (header, obsolete) = blocking(move || {
            let obsolete = change(&vault, &*keystore, &mut header)?;
            Ok((header, obsolete))
        })
        .await?;
        self.save_header(&header).await?;
        *guard = Some(header);
        drop(guard);
        let keystore = self.inner.keystore.clone();
        let _ =
            blocking(move || obsolete.iter().try_for_each(|entry| keystore.delete(entry))).await;
        self.emit(ClientEvent::VaultChanged);
        Ok(())
    }

    async fn save_header(&self, header: &VaultHeader) -> Result<()> {
        let bytes = serde_json::to_vec(header)
            .map_err(|_| Error::internal("Could not encode the vault header."))?;
        self.inner.store.set_setting(SETTING, &bytes).await
    }
}
