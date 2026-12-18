use enodia_core::{
    Error, Result,
    domain::RecordKind,
    ports::{Change, Record},
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Client, ClientEvent};

/// Payloads stay as text so that nothing outside `Zeroizing` buffers and the
/// final serialization holds them.
#[derive(Serialize, Deserialize)]
struct Contents {
    records: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    kind: RecordKind,
    id: Uuid,
    payload: Zeroizing<String>,
}

impl Client {
    /// Encrypted copy of the library under its own passphrase. It holds every
    /// key and password, so the user proves presence first, as for a key
    /// export.
    pub async fn export_backup(
        &self,
        password: Option<Zeroizing<String>>,
        passphrase: Zeroizing<String>,
    ) -> Result<Vec<u8>> {
        self.reauthenticate(password).await?;
        let mut records = Vec::new();
        for kind in RecordKind::ALL {
            for record in self.inner.repo.list(kind).await? {
                let payload = std::str::from_utf8(&record.payload)
                    .map_err(|_| Error::storage("A stored record could not be read."))?;
                records.push(Entry {
                    kind,
                    id: record.id,
                    payload: Zeroizing::new(payload.to_owned()),
                });
            }
        }
        let plain = Zeroizing::new(
            serde_json::to_vec(&Contents { records })
                .map_err(|_| Error::internal("Could not encode the backup."))?,
        );
        tokio::task::spawn_blocking(move || enodia_vault::backup::encrypt(&passphrase, &plain))
            .await
            .map_err(|_| Error::internal("The backup stopped unexpectedly."))?
    }

    /// Adds the records of a backup, replacing the ones with the same id.
    /// Returns how many were restored. All or nothing.
    pub async fn restore_backup(
        &self,
        file: Vec<u8>,
        passphrase: Zeroizing<String>,
    ) -> Result<usize> {
        let plain =
            tokio::task::spawn_blocking(move || enodia_vault::backup::decrypt(&passphrase, &file))
                .await
                .map_err(|_| Error::internal("The restore stopped unexpectedly."))??;
        let contents: Contents = serde_json::from_slice(&plain)
            .map_err(|_| Error::invalid("This backup could not be read."))?;
        let count = contents.records.len();
        let changes = contents
            .records
            .into_iter()
            .map(|entry| {
                Change::Put(Record {
                    kind: entry.kind,
                    id: entry.id,
                    payload: Zeroizing::new(entry.payload.as_bytes().to_vec()),
                })
            })
            .collect();
        self.inner.repo.commit(changes).await?;
        self.emit(ClientEvent::LibraryChanged);
        Ok(count)
    }
}
