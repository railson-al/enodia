//! Storage primitives for the sync engine. Everything runs inside one
//! transaction, so records, outbox and cursors can never disagree.

use enodia_core::{Error, Result, domain::RecordKind};
use sqlx::{Row, Sqlite, Transaction, sqlite::SqliteRow};
use uuid::Uuid;

use crate::{Store, store::db};

pub struct SyncTx(Transaction<'static, Sqlite>);

pub struct StoredRecord {
    pub kind: RecordKind,
    /// `None` is a tombstone.
    pub payload: Option<Vec<u8>>,
    pub version: Option<Vec<u8>>,
}

pub struct LogEntry {
    pub op_id: Uuid,
    pub entity_id: Uuid,
    pub control: bool,
    pub device_id: Uuid,
    pub sequence: u64,
    pub version: Vec<u8>,
    pub envelope: Vec<u8>,
}

pub struct ConflictRow {
    pub op_id: Uuid,
    pub entity_id: Uuid,
    pub device_id: Uuid,
    pub version: Vec<u8>,
    pub payload: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct RemoteCursor {
    pub log_id: Option<Uuid>,
    pub pull: u64,
    pub push: u64,
}

fn unreadable() -> Error {
    Error::storage("A stored record could not be read.")
}

fn uuid(row: &SqliteRow, column: &str) -> Result<Uuid> {
    Uuid::from_slice(row.try_get(column).map_err(db)?).map_err(|_| unreadable())
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::invalid("A change has an invalid structure."))
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn conflict(row: &SqliteRow) -> Result<ConflictRow> {
    Ok(ConflictRow {
        op_id: uuid(row, "op_id")?,
        entity_id: uuid(row, "entity_id")?,
        device_id: uuid(row, "device_id")?,
        version: row.try_get("version").map_err(db)?,
        payload: row.try_get("payload").map_err(db)?,
    })
}

impl Store {
    pub async fn sync_tx(&self) -> Result<SyncTx> {
        Ok(SyncTx(
            self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?,
        ))
    }

    /// Entries after `cursor`, with their positions, and the last position.
    /// Entries that came from `exclude` are skipped but still counted.
    pub async fn log_page(
        &self,
        cursor: u64,
        limit: usize,
        max_bytes: usize,
        exclude: Option<&str>,
    ) -> Result<(Vec<Vec<u8>>, u64, u64)> {
        // Read first: anything written meanwhile is after it.
        let head: i64 = sqlx::query_scalar(
            "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'sync_log'), 0)",
        )
        .fetch_one(&self.pool)
        .await
        .map_err(db)?;
        let rows = sqlx::query(
            "SELECT position, envelope, origin FROM sync_log WHERE position > ? ORDER BY position LIMIT ?",
        )
        .bind(signed(cursor)?)
        .bind(signed(limit as u64)?)
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        let (mut out, mut next, mut bytes) = (Vec::new(), cursor, 0);
        let complete = rows.len() < limit;
        for row in &rows {
            let envelope: Vec<u8> = row.try_get("envelope").map_err(db)?;
            let origin: Option<String> = row.try_get("origin").map_err(db)?;
            let skip = exclude.is_some() && origin.as_deref() == exclude;
            if !skip && !out.is_empty() && bytes + envelope.len() > max_bytes {
                return Ok((out, next, unsigned(head)));
            }
            next = unsigned(row.try_get("position").map_err(db)?);
            if !skip {
                bytes += envelope.len();
                out.push(envelope);
            }
        }
        let head = unsigned(head);
        // Replaced entries leave holes at the end.
        Ok((out, if complete { next.max(head) } else { next }, head))
    }

    pub async fn conflicts(&self) -> Result<Vec<ConflictRow>> {
        sqlx::query("SELECT * FROM sync_conflicts ORDER BY entity_id, op_id")
            .fetch_all(&self.pool)
            .await
            .map_err(db)?
            .iter()
            .map(conflict)
            .collect()
    }

    pub async fn remote(&self, name: &str) -> Result<RemoteCursor> {
        let mut tx = self.sync_tx().await?;
        tx.remote(name).await
    }

    /// Forgets everything about sync. Records are kept.
    pub async fn clear_sync(&self, settings: &[&str]) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        for statement in [
            "UPDATE records SET version = NULL",
            "DELETE FROM sync_log",
            "DELETE FROM sync_conflicts",
            "DELETE FROM sync_quarantine",
            "DELETE FROM sync_remotes",
        ] {
            sqlx::query(statement).execute(&mut *tx).await.map_err(db)?;
        }
        for name in settings {
            sqlx::query("DELETE FROM settings WHERE name = ?")
                .bind(*name)
                .execute(&mut *tx)
                .await
                .map_err(db)?;
        }
        tx.commit().await.map_err(db)
    }
}

impl SyncTx {
    pub async fn commit(self) -> Result<()> {
        self.0.commit().await.map_err(db)
    }

    pub async fn setting(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        sqlx::query_scalar("SELECT value FROM settings WHERE name = ?")
            .bind(name)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(db)
    }

    pub async fn set_setting(&mut self, name: &str, value: &[u8]) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (name, value) VALUES (?, ?)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        )
        .bind(name)
        .bind(value)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    /// The record, deleted or not.
    pub async fn record(&mut self, id: Uuid) -> Result<Option<StoredRecord>> {
        let row = sqlx::query("SELECT kind, payload, version FROM records WHERE id = ?")
            .bind(id.as_bytes().as_slice())
            .fetch_optional(&mut *self.0)
            .await
            .map_err(db)?;
        row.map(|row| {
            let kind: String = row.try_get("kind").map_err(db)?;
            Ok(StoredRecord {
                kind: RecordKind::parse(&kind).ok_or_else(unreadable)?,
                payload: row.try_get("payload").map_err(db)?,
                version: row.try_get("version").map_err(db)?,
            })
        })
        .transpose()
    }

    pub async fn record_ids(&mut self) -> Result<Vec<Uuid>> {
        sqlx::query("SELECT id FROM records ORDER BY id")
            .fetch_all(&mut *self.0)
            .await
            .map_err(db)?
            .iter()
            .map(|row| uuid(row, "id"))
            .collect()
    }

    pub async fn put_record(&mut self, id: Uuid, record: &StoredRecord) -> Result<()> {
        sqlx::query(
            "INSERT INTO records (id, kind, payload, deleted, version) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET
               kind = excluded.kind, payload = excluded.payload, deleted = excluded.deleted,
               version = excluded.version, revision = revision + 1",
        )
        .bind(id.as_bytes().as_slice())
        .bind(record.kind.as_str())
        .bind(&record.payload)
        .bind(record.payload.is_none())
        .bind(&record.version)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    pub async fn knows(&mut self, op_id: Uuid) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sync_log WHERE op_id = ?)")
            .bind(op_id.as_bytes().as_slice())
            .fetch_one(&mut *self.0)
            .await
            .map_err(db)
    }

    /// Operation stored for a device and sequence, if it was not replaced.
    pub async fn operation_at(&mut self, device: Uuid, sequence: u64) -> Result<Option<Uuid>> {
        let row = sqlx::query("SELECT op_id FROM sync_log WHERE device_id = ? AND sequence = ?")
            .bind(device.as_bytes().as_slice())
            .bind(signed(sequence)?)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(db)?;
        row.map(|row| uuid(&row, "op_id")).transpose()
    }

    pub async fn last_sequence(&mut self, device: Uuid) -> Result<u64> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE(MAX(sequence), 0) FROM sync_log WHERE device_id = ?",
        )
        .bind(device.as_bytes().as_slice())
        .fetch_one(&mut *self.0)
        .await
        .map(unsigned)
        .map_err(db)
    }

    /// `(op_id, version)` of the entries kept for a record.
    pub async fn log_versions(&mut self, entity: Uuid) -> Result<Vec<(Uuid, Vec<u8>)>> {
        sqlx::query("SELECT op_id, version FROM sync_log WHERE entity_id = ?")
            .bind(entity.as_bytes().as_slice())
            .fetch_all(&mut *self.0)
            .await
            .map_err(db)?
            .iter()
            .map(|row| Ok((uuid(row, "op_id")?, row.try_get("version").map_err(db)?)))
            .collect()
    }

    pub async fn add_log(&mut self, entry: &LogEntry, origin: Option<&str>) -> Result<()> {
        sqlx::query(
            "INSERT INTO sync_log (op_id, entity_id, control, device_id, sequence, version, envelope, origin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(entry.op_id.as_bytes().as_slice())
        .bind(entry.entity_id.as_bytes().as_slice())
        .bind(entry.control)
        .bind(entry.device_id.as_bytes().as_slice())
        .bind(signed(entry.sequence)?)
        .bind(&entry.version)
        .bind(&entry.envelope)
        .bind(origin)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    /// Treats every entry as new for `name`, which lost its log.
    pub async fn clear_origin(&mut self, name: &str) -> Result<()> {
        sqlx::query("UPDATE sync_log SET origin = NULL WHERE origin = ?")
            .bind(name)
            .execute(&mut *self.0)
            .await
            .map_err(db)?;
        Ok(())
    }

    pub async fn remove_log(&mut self, op_id: Uuid) -> Result<()> {
        self.delete("DELETE FROM sync_log WHERE op_id = ?", op_id)
            .await
    }

    pub async fn conflicts(&mut self, entity: Uuid) -> Result<Vec<ConflictRow>> {
        sqlx::query("SELECT * FROM sync_conflicts WHERE entity_id = ? ORDER BY op_id")
            .bind(entity.as_bytes().as_slice())
            .fetch_all(&mut *self.0)
            .await
            .map_err(db)?
            .iter()
            .map(conflict)
            .collect()
    }

    pub async fn add_conflict(&mut self, row: &ConflictRow) -> Result<()> {
        sqlx::query(
            "INSERT INTO sync_conflicts (op_id, entity_id, device_id, version, payload)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(row.op_id.as_bytes().as_slice())
        .bind(row.entity_id.as_bytes().as_slice())
        .bind(row.device_id.as_bytes().as_slice())
        .bind(&row.version)
        .bind(&row.payload)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    pub async fn remove_conflict(&mut self, op_id: Uuid) -> Result<()> {
        self.delete("DELETE FROM sync_conflicts WHERE op_id = ?", op_id)
            .await
    }

    /// Keeps at most `limit` entries; older ones are dropped.
    pub async fn quarantine(
        &mut self,
        op_id: Uuid,
        envelope: &[u8],
        origin: &str,
        limit: usize,
    ) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO sync_quarantine (op_id, envelope, origin) VALUES (?, ?, ?)",
        )
        .bind(op_id.as_bytes().as_slice())
        .bind(envelope)
        .bind(origin)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        sqlx::query(
            "DELETE FROM sync_quarantine WHERE rowid NOT IN
             (SELECT rowid FROM sync_quarantine ORDER BY rowid DESC LIMIT ?)",
        )
        .bind(signed(limit as u64)?)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    /// Empties the quarantine for another attempt.
    pub async fn take_quarantine(&mut self) -> Result<Vec<(Vec<u8>, String)>> {
        let rows = sqlx::query("SELECT envelope, origin FROM sync_quarantine ORDER BY rowid")
            .fetch_all(&mut *self.0)
            .await
            .map_err(db)?;
        sqlx::query("DELETE FROM sync_quarantine")
            .execute(&mut *self.0)
            .await
            .map_err(db)?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("envelope").map_err(db)?,
                    row.try_get("origin").map_err(db)?,
                ))
            })
            .collect()
    }

    pub async fn remote(&mut self, name: &str) -> Result<RemoteCursor> {
        let row = sqlx::query("SELECT * FROM sync_remotes WHERE name = ?")
            .bind(name)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(db)?;
        let Some(row) = row else {
            return Ok(RemoteCursor::default());
        };
        let log_id: Option<Vec<u8>> = row.try_get("log_id").map_err(db)?;
        Ok(RemoteCursor {
            log_id: log_id
                .map(|bytes| Uuid::from_slice(&bytes).map_err(|_| unreadable()))
                .transpose()?,
            pull: unsigned(row.try_get("pull_cursor").map_err(db)?),
            push: unsigned(row.try_get("push_cursor").map_err(db)?),
        })
    }

    pub async fn set_remote(&mut self, name: &str, cursor: &RemoteCursor) -> Result<()> {
        sqlx::query(
            "INSERT INTO sync_remotes (name, log_id, pull_cursor, push_cursor) VALUES (?, ?, ?, ?)
             ON CONFLICT (name) DO UPDATE SET log_id = excluded.log_id,
               pull_cursor = excluded.pull_cursor, push_cursor = excluded.push_cursor",
        )
        .bind(name)
        .bind(cursor.log_id.map(|id| id.as_bytes().to_vec()))
        .bind(signed(cursor.pull)?)
        .bind(signed(cursor.push)?)
        .execute(&mut *self.0)
        .await
        .map_err(db)?;
        Ok(())
    }

    async fn delete(&mut self, statement: &'static str, op_id: Uuid) -> Result<()> {
        sqlx::query(statement)
            .bind(op_id.as_bytes().as_slice())
            .execute(&mut *self.0)
            .await
            .map_err(db)?;
        Ok(())
    }
}
