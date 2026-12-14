use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use enodia_core::{Error, Result, domain::RecordKind};
use sqlx::{
    Row, SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use uuid::Uuid;

static MIGRATOR: Migrator = sqlx::migrate!();

#[derive(Clone)]
pub struct Store {
    pub(crate) pool: SqlitePool,
}

pub struct RecordRow {
    pub kind: RecordKind,
    pub id: Uuid,
    /// `None` writes a tombstone.
    pub payload: Option<Vec<u8>>,
}

pub(crate) fn db(_: sqlx::Error) -> Error {
    // The driver message may contain paths or SQL; keep it out of the UI.
    Error::storage("The local database could not complete the operation.")
}

fn io(_: std::io::Error) -> Error {
    Error::storage("The data directory is not accessible.")
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(io)
}

#[cfg(not(unix))]
fn restrict(_: &Path, _: u32) -> Result<()> {
    // The per-user application data directory already has a private ACL.
    Ok(())
}

impl Store {
    /// Opens (creating if needed) the database in `directory`.
    pub async fn open(directory: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory).map_err(io)?;
        restrict(directory, 0o700)?;
        let path = directory.join("enodia.db");
        let existed = path.exists();
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(db)?;
        restrict(&path, 0o600)?;
        let store = Self { pool };
        if existed && store.has_pending_migrations().await? {
            store
                .snapshot(&directory.join("enodia.pre-migration.db"))
                .await?;
        }
        MIGRATOR.run(&store.pool).await.map_err(|_| {
            Error::storage(
                "The local database was made by another version of Enodia and could not be upgraded.",
            )
        })?;
        Ok(store)
    }

    async fn has_pending_migrations(&self) -> Result<bool> {
        let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0);
        Ok(applied < i64::try_from(MIGRATOR.iter().count()).unwrap_or(i64::MAX))
    }

    /// Consistent copy of a live database. Replaces `target`.
    pub async fn snapshot(&self, target: &PathBuf) -> Result<()> {
        if target.exists() {
            std::fs::remove_file(target).map_err(io)?;
        }
        sqlx::query("VACUUM INTO ?")
            .bind(target.to_string_lossy().into_owned())
            .execute(&self.pool)
            .await
            .map_err(db)?;
        restrict(target, 0o600)
    }

    pub async fn setting(&self, name: &str) -> Result<Option<Vec<u8>>> {
        sqlx::query_scalar("SELECT value FROM settings WHERE name = ?")
            .bind(name)
            .fetch_optional(&self.pool)
            .await
            .map_err(db)
    }

    pub async fn set_setting(&self, name: &str, value: &[u8]) -> Result<()> {
        sqlx::query(
            "INSERT INTO settings (name, value) VALUES (?, ?)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        )
        .bind(name)
        .bind(value)
        .execute(&self.pool)
        .await
        .map_err(db)?;
        Ok(())
    }

    pub async fn delete_setting(&self, name: &str) -> Result<()> {
        sqlx::query("DELETE FROM settings WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await
            .map_err(db)?;
        Ok(())
    }

    pub async fn records(&self, kind: RecordKind) -> Result<Vec<(Uuid, Vec<u8>)>> {
        let rows = sqlx::query("SELECT id, payload FROM records WHERE kind = ? AND deleted = 0")
            .bind(kind.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(db)?;
        rows.iter()
            .map(|row| {
                let id = Uuid::from_slice(row.try_get("id").map_err(db)?)
                    .map_err(|_| Error::storage("A stored record could not be read."))?;
                Ok((id, row.try_get("payload").map_err(db)?))
            })
            .collect()
    }

    pub async fn record(&self, kind: RecordKind, id: Uuid) -> Result<Option<Vec<u8>>> {
        sqlx::query_scalar("SELECT payload FROM records WHERE id = ? AND kind = ? AND deleted = 0")
            .bind(id.as_bytes().as_slice())
            .bind(kind.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(db)
    }

    /// Applies every row in one transaction.
    pub async fn write(&self, rows: Vec<RecordRow>) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        for row in rows {
            sqlx::query(
                "INSERT INTO records (id, kind, payload, deleted) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET
                   payload = excluded.payload, deleted = excluded.deleted,
                   revision = revision + 1",
            )
            .bind(row.id.as_bytes().as_slice())
            .bind(row.kind.as_str())
            .bind(&row.payload)
            .bind(row.payload.is_none())
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        }
        tx.commit().await.map_err(db)
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A profile from before sync existed keeps its data, and a copy of the
    /// old file stays next to the upgraded one.
    #[tokio::test]
    async fn upgrades_every_older_version() {
        let versions = MIGRATOR.iter().count();
        for applied in 1..versions {
            let dir = tempfile::tempdir().unwrap();
            let old = Store::open(dir.path()).await.unwrap();
            // Rebuilds the file as that version left it.
            old.close().await;
            for name in ["enodia.db", "enodia.db-wal", "enodia.db-shm"] {
                let _ = std::fs::remove_file(dir.path().join(name));
            }
            let options = SqliteConnectOptions::new()
                .filename(dir.path().join("enodia.db"))
                .create_if_missing(true);
            let pool = SqlitePoolOptions::new()
                .connect_with(options)
                .await
                .unwrap();
            let until = MIGRATOR.iter().nth(applied - 1).unwrap().version;
            MIGRATOR.run_to(until, &pool).await.unwrap();
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO records (id, kind, payload, deleted) VALUES (?, 'host', ?, 0)",
            )
            .bind(id.as_bytes().as_slice())
            .bind(b"sealed".as_slice())
            .execute(&pool)
            .await
            .unwrap();
            pool.close().await;

            let store = Store::open(dir.path()).await.unwrap();
            let found = store.record(RecordKind::Host, id).await.unwrap();
            assert_eq!(found.as_deref(), Some(b"sealed".as_slice()));
            assert!(store.sync_tx().await.is_ok());
            assert!(dir.path().join("enodia.pre-migration.db").exists());
            store.close().await;
            assert!(
                !Store::open(dir.path())
                    .await
                    .unwrap()
                    .has_pending_migrations()
                    .await
                    .unwrap()
            );
        }
    }
}
