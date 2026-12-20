use async_trait::async_trait;
use enodia_core::{
    Result,
    domain::RecordKind,
    ports::{Change, Record, RecordRepository},
};
use enodia_vault::Vault;
use uuid::Uuid;

use crate::{RecordRow, Store};

/// [`RecordRepository`] that seals every payload with the vault.
pub struct SealedLibrary {
    store: Store,
    vault: Vault,
}

/// Vault context of a stored record.
pub fn record_context(kind: RecordKind, id: Uuid) -> String {
    format!("enodia/record/v1/{}/{id}", kind.as_str())
}

impl SealedLibrary {
    pub fn new(store: Store, vault: Vault) -> Self {
        Self { store, vault }
    }
}

#[async_trait]
impl RecordRepository for SealedLibrary {
    async fn list(&self, kind: RecordKind) -> Result<Vec<Record>> {
        self.store
            .records(kind)
            .await?
            .into_iter()
            .map(|(id, sealed)| {
                let payload = self.vault.open(&record_context(kind, id), &sealed)?;
                Ok(Record { kind, id, payload })
            })
            .collect()
    }

    async fn get(&self, kind: RecordKind, id: Uuid) -> Result<Option<Record>> {
        let Some(sealed) = self.store.record(kind, id).await? else {
            return Ok(None);
        };
        let payload = self.vault.open(&record_context(kind, id), &sealed)?;
        Ok(Some(Record { kind, id, payload }))
    }

    async fn commit(&self, changes: Vec<Change>) -> Result<()> {
        let rows = changes
            .into_iter()
            .map(|change| match change {
                Change::Put(record) => Ok(RecordRow {
                    payload: Some(
                        self.vault
                            .seal(&record_context(record.kind, record.id), &record.payload)?,
                    ),
                    kind: record.kind,
                    id: record.id,
                }),
                Change::Delete { kind, id } => Ok(RecordRow {
                    kind,
                    id,
                    payload: None,
                }),
            })
            .collect::<Result<Vec<_>>>()?;
        self.store.write(rows).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enodia_core::{ErrorCode, domain::HostDraft, library::Library};
    use std::sync::Arc;

    fn draft() -> HostDraft {
        HostDraft {
            id: None,
            name: "api-prod-marker".into(),
            address: "marker.example.com".into(),
            port: 22,
            username: "root".into(),
            identity_id: None,
            group_id: None,
            tags: vec![],
            notes: "private-note-marker".into(),
            session_mode: Default::default(),
            environment: Default::default(),
            icon: None,
            color: None,
        }
    }

    #[tokio::test]
    async fn survives_restart_and_leaks_nothing_in_clear() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::default();
        let header = vault.create(Some("correct horse"), None).unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let library = Library::new(Arc::new(SealedLibrary::new(store.clone(), vault)));
        let host = library.save_host(draft()).await.unwrap();
        store.close().await;

        for entry in std::fs::read_dir(dir.path()).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(6).any(|w| w == b"marker"));
        }

        let store = Store::open(dir.path()).await.unwrap();
        let vault = Vault::default();
        let library = Library::new(Arc::new(SealedLibrary::new(store, vault.clone())));
        assert_eq!(
            library.hosts().await.unwrap_err().code,
            ErrorCode::VaultLocked
        );
        vault
            .unlock_with_password(&header, "correct horse")
            .unwrap();
        assert_eq!(library.hosts().await.unwrap(), [host]);
    }

    #[tokio::test]
    async fn swapped_rows_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let vault = Vault::default();
        vault.create(Some("correct horse"), None).unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let library = Library::new(Arc::new(SealedLibrary::new(store.clone(), vault)));
        let a = library.save_host(draft()).await.unwrap();
        let b = library.save_host(draft()).await.unwrap();
        let stolen = store.record(RecordKind::Host, a.id).await.unwrap();
        store
            .write(vec![RecordRow {
                kind: RecordKind::Host,
                id: b.id,
                payload: stolen,
            }])
            .await
            .unwrap();
        assert_eq!(
            library.host(b.id).await.unwrap_err().code,
            ErrorCode::Storage
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let _store = Store::open(dir.path()).await.unwrap();
        let mode = std::fs::metadata(dir.path().join("enodia.db"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0);
    }
}
