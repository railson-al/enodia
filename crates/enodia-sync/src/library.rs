use async_trait::async_trait;
use enodia_core::{
    Result,
    domain::RecordKind,
    ports::{Change, Record, RecordRepository},
};
use enodia_storage::{SealedLibrary, Store};
use enodia_vault::Vault;
use uuid::Uuid;

use crate::SyncEngine;

/// The library with an outbox: once sync is set up, every change is stored
/// together with the envelope that carries it.
pub struct SyncedLibrary {
    sealed: SealedLibrary,
    engine: SyncEngine,
}

impl SyncedLibrary {
    pub fn new(store: Store, vault: Vault) -> Self {
        Self {
            sealed: SealedLibrary::new(store.clone(), vault.clone()),
            engine: SyncEngine::new(store, vault),
        }
    }
}

#[async_trait]
impl RecordRepository for SyncedLibrary {
    async fn list(&self, kind: RecordKind) -> Result<Vec<Record>> {
        self.sealed.list(kind).await
    }

    async fn get(&self, kind: RecordKind, id: Uuid) -> Result<Option<Record>> {
        self.sealed.get(kind, id).await
    }

    async fn commit(&self, changes: Vec<Change>) -> Result<()> {
        self.engine.commit(changes).await
    }
}
