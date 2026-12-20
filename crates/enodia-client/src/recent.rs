//! Hosts this device reached: when, and the ones that were never saved.

use std::{collections::HashMap, sync::PoisonError};

use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Host, HostDraft},
};
use uuid::Uuid;

use crate::{Client, sync::now};

const SETTING: &str = "last_connected";
const CONTEXT: &str = "enodia/setting/v1/last_connected";
const MAX_UNSAVED: usize = 100;

impl Client {
    /// A saved host, or one opened by address in this run.
    pub(crate) async fn host(&self, id: Uuid) -> Result<Host> {
        let unsaved = self
            .inner
            .unsaved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|host| host.id == id)
            .cloned();
        match unsaved {
            Some(host) => Ok(host),
            None => self.library().host(id).await,
        }
    }

    /// Accepts an address to connect to without adding it to the library.
    pub fn unsaved_host(&self, username: String, address: String, port: u16) -> Result<Host> {
        let host = HostDraft {
            id: None,
            name: String::new(),
            address,
            port,
            username,
            identity_id: None,
            group_id: None,
            tags: Vec::new(),
            notes: String::new(),
            session_mode: Default::default(),
            environment: Default::default(),
            icon: None,
            color: None,
        }
        .validate(0)?;
        let mut unsaved = self
            .inner
            .unsaved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let known = unsaved.iter().find(|other| {
            (&other.username, &other.address, other.port)
                == (&host.username, &host.address, host.port)
        });
        if let Some(known) = known {
            return Ok(known.clone());
        }
        if unsaved.len() >= MAX_UNSAVED {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many unsaved hosts. Save the ones you use often.",
            ));
        }
        unsaved.push(host.clone());
        Ok(host)
    }

    /// When this device last reached each saved host, in seconds since the
    /// Unix epoch. Sealed and kept out of the library, so it never syncs.
    pub async fn last_connected(&self) -> Result<HashMap<Uuid, u64>> {
        let Some(sealed) = self.inner.store.setting(SETTING).await? else {
            return Ok(HashMap::new());
        };
        let plain = self.inner.vault.open(CONTEXT, &sealed)?;
        Ok(serde_json::from_slice(&plain).unwrap_or_default())
    }

    /// Only informative, so a failure never affects the connection.
    pub(crate) async fn remember_connected(&self, host_id: Uuid) {
        let _ = self.write_connected(host_id).await;
    }

    async fn write_connected(&self, host_id: Uuid) -> Result<()> {
        let _guard = self.inner.recent.lock().await;
        let mut times = self.last_connected().await?;
        times.insert(host_id, now());
        let saved = self.library().hosts().await?;
        times.retain(|id, _| saved.iter().any(|host| host.id == *id));
        let plain = serde_json::to_vec(&times)
            .map_err(|_| Error::internal("Could not encode the connection times."))?;
        let sealed = self.inner.vault.seal(CONTEXT, &plain)?;
        self.inner.store.set_setting(SETTING, &sealed).await
    }
}
