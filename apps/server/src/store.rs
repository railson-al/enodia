//! Everything the server keeps: public device keys, token hashes and
//! envelopes it cannot open.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{
    Device, Envelope, VersionVector,
    api::{Page, RegisteredDevice},
    from_bytes, limits, to_bytes,
};
use sha2::{Digest, Sha256};
use sqlx::{
    Row, SqlitePool,
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use tokio::sync::watch;
use uuid::Uuid;
use zeroize::Zeroizing;

static MIGRATOR: Migrator = sqlx::migrate!();
const DATABASE: &str = "server.db";
const SETUP: &str = "setup-token";
pub const TOKEN_LIFE: Duration = Duration::from_secs(3600);
const TOKENS_PER_DEVICE: i64 = 8;

#[derive(Clone)]
pub struct ServerStore {
    pool: SqlitePool,
    directory: PathBuf,
    log_id: Uuid,
    /// Last log position, to wake up devices that wait for changes.
    head: watch::Sender<u64>,
    /// Serialises writers and knows how many bytes the log holds.
    used: Arc<tokio::sync::Mutex<u64>>,
}

fn db(error: sqlx::Error) -> Error {
    tracing::error!(%error, "database error");
    Error::storage("The server could not complete the operation.")
}

fn io(_: std::io::Error) -> Error {
    Error::storage("The data directory is not accessible.")
}

fn unreadable() -> Error {
    Error::storage("A stored entry could not be read.")
}

fn signed(value: u64) -> Result<i64> {
    i64::try_from(value).map_err(|_| Error::invalid("The message could not be read."))
}

fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

#[cfg(unix)]
fn restrict(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).map_err(io)
}

#[cfg(not(unix))]
fn restrict(_: &Path, _: u32) -> Result<()> {
    Ok(())
}

pub fn random_secret() -> Result<Zeroizing<String>> {
    use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
    let mut bytes = Zeroizing::new([0_u8; 32]);
    getrandom::fill(&mut *bytes)
        .map_err(|_| Error::internal("The system random generator is unavailable."))?;
    Ok(Zeroizing::new(BASE64_URL_SAFE_NO_PAD.encode(*bytes)))
}

impl ServerStore {
    pub async fn open(directory: &Path) -> Result<Self> {
        std::fs::create_dir_all(directory).map_err(io)?;
        // A mounted volume may belong to root; its mode is the operator's.
        let _ = restrict(directory, 0o700);
        let path = directory.join(DATABASE);
        let existed = path.exists();
        let options = SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Full)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(8)
            .connect_with(options)
            .await
            .map_err(db)?;
        restrict(&path, 0o600)?;
        let applied: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap_or(0);
        if existed && applied < i64::try_from(MIGRATOR.iter().count()).unwrap_or(i64::MAX) {
            snapshot(&pool, &directory.join("server.pre-migration.db"), true).await?;
        }
        MIGRATOR.run(&pool).await.map_err(|_| {
            Error::storage("The database was made by another version and could not be upgraded.")
        })?;
        sqlx::query("INSERT OR IGNORE INTO meta (name, value) VALUES ('log_id', ?)")
            .bind(Uuid::new_v4().as_bytes().as_slice())
            .execute(&pool)
            .await
            .map_err(db)?;
        let log_id: Vec<u8> = sqlx::query_scalar("SELECT value FROM meta WHERE name = 'log_id'")
            .fetch_one(&pool)
            .await
            .map_err(db)?;
        let used: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(LENGTH(envelope)), 0) FROM log")
            .fetch_one(&pool)
            .await
            .map_err(db)?;
        let store = Self {
            log_id: Uuid::from_slice(&log_id).map_err(|_| unreadable())?,
            head: watch::Sender::new(0),
            used: Arc::new(tokio::sync::Mutex::new(unsigned(used))),
            directory: directory.to_owned(),
            pool,
        };
        store.head.send_replace(store.read_head().await?);
        Ok(store)
    }

    pub async fn ready(&self) -> bool {
        sqlx::query("SELECT 1 FROM meta LIMIT 1")
            .execute(&self.pool)
            .await
            .is_ok()
    }

    /// Consistent copy while the server runs. Never overwrites a file.
    pub async fn backup(&self, target: &Path) -> Result<()> {
        snapshot(&self.pool, target, false).await
    }

    // Setup

    /// New one-use token to register a device without another device. It is
    /// kept in a private file, so it never appears in logs.
    pub fn create_setup_token(&self) -> Result<Zeroizing<String>> {
        let token = random_secret()?;
        let path = self.directory.join(SETUP);
        let _ = std::fs::remove_file(&path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&path).map_err(io)?;
        std::io::Write::write_all(&mut file, token.as_bytes()).map_err(io)?;
        Ok(token)
    }

    pub fn setup_token(&self) -> Option<Zeroizing<String>> {
        std::fs::read_to_string(self.directory.join(SETUP))
            .ok()
            .map(Zeroizing::new)
    }

    /// Registers the first device and spends the token.
    pub async fn bootstrap(&self, token: &str, device: &Device) -> Result<()> {
        let _writer = self.used.lock().await;
        let expected = self.setup_token();
        if expected.is_none_or(|expected| hash(&expected) != hash(token)) {
            return Err(Error::new(
                ErrorCode::AuthenticationFailed,
                "This setup token is not valid or was already used.",
            ));
        }
        self.insert_device(device).await?;
        std::fs::remove_file(self.directory.join(SETUP)).map_err(io)
    }

    // Devices

    pub async fn add_device(&self, device: &Device) -> Result<()> {
        let _writer = self.used.lock().await;
        self.insert_device(device).await
    }

    async fn insert_device(&self, device: &Device) -> Result<()> {
        device.validate()?;
        let row = sqlx::query("SELECT keys, revoked FROM devices WHERE id = ?")
            .bind(device.id.as_bytes().as_slice())
            .fetch_optional(&self.pool)
            .await
            .map_err(db)?;
        let keys = to_bytes(device)?;
        if let Some(row) = row {
            let same = row.try_get::<Vec<u8>, _>("keys").map_err(db)? == keys;
            if same && !row.try_get::<bool, _>("revoked").map_err(db)? {
                return Ok(());
            }
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "This device was revoked or uses other keys. Pair it again.",
            ));
        }
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM devices")
            .fetch_one(&self.pool)
            .await
            .map_err(db)?;
        if unsigned(count) >= limits::DEVICES as u64 {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This server has too many devices.",
            ));
        }
        sqlx::query("INSERT INTO devices (id, keys) VALUES (?, ?)")
            .bind(device.id.as_bytes().as_slice())
            .bind(keys)
            .execute(&self.pool)
            .await
            .map_err(db)?;
        Ok(())
    }

    /// Keys of a device, revoked or not.
    async fn device(&self, id: Uuid) -> Result<Option<(Device, bool)>> {
        let row = sqlx::query("SELECT keys, revoked FROM devices WHERE id = ?")
            .bind(id.as_bytes().as_slice())
            .fetch_optional(&self.pool)
            .await
            .map_err(db)?;
        row.map(|row| {
            let keys: Vec<u8> = row.try_get("keys").map_err(db)?;
            Ok((from_bytes(&keys)?, row.try_get("revoked").map_err(db)?))
        })
        .transpose()
    }

    pub async fn active_device(&self, id: Uuid) -> Result<Option<Device>> {
        Ok(self
            .device(id)
            .await?
            .and_then(|(device, revoked)| (!revoked).then_some(device)))
    }

    pub async fn devices(&self) -> Result<Vec<RegisteredDevice>> {
        sqlx::query("SELECT id, revoked FROM devices ORDER BY rowid")
            .fetch_all(&self.pool)
            .await
            .map_err(db)?
            .iter()
            .map(|row| {
                Ok(RegisteredDevice {
                    id: Uuid::from_slice(row.try_get("id").map_err(db)?)
                        .map_err(|_| unreadable())?,
                    revoked: row.try_get("revoked").map_err(db)?,
                })
            })
            .collect()
    }

    pub async fn revoke(&self, id: Uuid) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        let changed = sqlx::query("UPDATE devices SET revoked = 1 WHERE id = ?")
            .bind(id.as_bytes().as_slice())
            .execute(&mut *tx)
            .await
            .map_err(db)?
            .rows_affected();
        if changed == 0 {
            return Err(Error::not_found("Device"));
        }
        sqlx::query("DELETE FROM tokens WHERE device_id = ?")
            .bind(id.as_bytes().as_slice())
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)
    }

    // Tokens

    pub async fn issue_token(&self, device: Uuid) -> Result<Zeroizing<String>> {
        let token = random_secret()?;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        // Checked inside the transaction, so a revocation cannot slip in.
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM devices WHERE id = ? AND revoked = 0)",
        )
        .bind(device.as_bytes().as_slice())
        .fetch_one(&mut *tx)
        .await
        .map_err(db)?;
        if !active {
            return Err(Error::new(
                ErrorCode::AuthenticationFailed,
                "This device is not registered.",
            ));
        }
        sqlx::query(
            "DELETE FROM tokens WHERE expires_at <= ?1 OR hash IN (
               SELECT hash FROM tokens WHERE device_id = ?2
               ORDER BY expires_at DESC LIMIT -1 OFFSET ?3)",
        )
        .bind(now())
        .bind(device.as_bytes().as_slice())
        .bind(TOKENS_PER_DEVICE - 1)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
        sqlx::query("INSERT INTO tokens (hash, device_id, expires_at) VALUES (?, ?, ?)")
            .bind(hash(&token))
            .bind(device.as_bytes().as_slice())
            .bind(now() + signed(TOKEN_LIFE.as_secs())?)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        tx.commit().await.map_err(db)?;
        Ok(token)
    }

    pub async fn token_device(&self, token: &str) -> Result<Option<Uuid>> {
        let id: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT device_id FROM tokens JOIN devices ON devices.id = device_id
             WHERE hash = ? AND expires_at > ? AND revoked = 0",
        )
        .bind(hash(token))
        .bind(now())
        .fetch_optional(&self.pool)
        .await
        .map_err(db)?;
        id.map(|id| Uuid::from_slice(&id).map_err(|_| unreadable()))
            .transpose()
    }

    // Log

    async fn read_head(&self) -> Result<u64> {
        sqlx::query_scalar::<_, i64>(
            "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'log'), 0)",
        )
        .fetch_one(&self.pool)
        .await
        .map(unsigned)
        .map_err(db)
    }

    pub fn watch_head(&self) -> watch::Receiver<u64> {
        self.head.subscribe()
    }

    pub async fn pull(&self, cursor: u64) -> Result<Page> {
        // Read first: anything appended meanwhile is after it.
        let head = self.read_head().await?;
        let rows = sqlx::query(
            "SELECT position, envelope FROM log WHERE position > ? ORDER BY position LIMIT ?",
        )
        .bind(signed(cursor)?)
        .bind(signed(limits::BATCH as u64)?)
        .fetch_all(&self.pool)
        .await
        .map_err(db)?;
        let (mut envelopes, mut next, mut bytes) = (Vec::new(), cursor, 0);
        let mut complete = rows.len() < limits::BATCH;
        for row in &rows {
            let envelope: Vec<u8> = row.try_get("envelope").map_err(db)?;
            if !envelopes.is_empty() && bytes + envelope.len() > limits::BODY / 2 {
                complete = false;
                break;
            }
            bytes += envelope.len();
            next = unsigned(row.try_get("position").map_err(db)?);
            envelopes.push(from_bytes(&envelope)?);
        }
        // Replaced entries leave holes at the end.
        if complete {
            next = next.max(head);
        }
        Ok(Page {
            log_id: self.log_id,
            envelopes,
            next,
            head,
        })
    }

    /// Appends what is new and drops what it replaces. The version vectors
    /// are visible, so the server compacts without reading content.
    pub async fn push(&self, envelopes: &[Envelope], quota: u64) -> Result<()> {
        if envelopes.len() > limits::BATCH {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many changes in one request.",
            ));
        }
        for envelope in envelopes {
            let author = self.device(envelope.header.device_id).await?;
            let (author, _) =
                author.ok_or_else(|| Error::invalid("A change comes from an unknown device."))?;
            envelope.verify(&author.signing)?;
        }
        let mut used = self.used.lock().await;
        let mut total = *used;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        for envelope in envelopes {
            let header = &envelope.header;
            let taken: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM log WHERE op_id = ?1 OR (device_id = ?2 AND sequence = ?3))",
            )
            .bind(header.op_id.as_bytes().as_slice())
            .bind(header.device_id.as_bytes().as_slice())
            .bind(signed(header.sequence)?)
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
            if taken {
                continue;
            }
            if !header.control {
                let rows = sqlx::query(
                    "SELECT position, version, LENGTH(envelope) AS size FROM log WHERE entity_id = ?",
                )
                .bind(header.entity_id.as_bytes().as_slice())
                .fetch_all(&mut *tx)
                .await
                .map_err(db)?;
                let mut obsolete = false;
                for row in rows {
                    let known: VersionVector = from_bytes(row.try_get("version").map_err(db)?)?;
                    if known.covers(&header.version) {
                        obsolete = true;
                    } else if header.version.covers(&known) {
                        sqlx::query("DELETE FROM log WHERE position = ?")
                            .bind(row.try_get::<i64, _>("position").map_err(db)?)
                            .execute(&mut *tx)
                            .await
                            .map_err(db)?;
                        let size = unsigned(row.try_get("size").map_err(db)?);
                        total = total.saturating_sub(size);
                    }
                }
                if obsolete {
                    continue;
                }
            }
            let bytes = to_bytes(envelope)?;
            total += bytes.len() as u64;
            if total > quota {
                return Err(Error::new(
                    ErrorCode::LimitExceeded,
                    "The server has no space left for sync data.",
                ));
            }
            sqlx::query(
                "INSERT INTO log (op_id, entity_id, device_id, sequence, version, envelope)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(header.op_id.as_bytes().as_slice())
            .bind(header.entity_id.as_bytes().as_slice())
            .bind(header.device_id.as_bytes().as_slice())
            .bind(signed(header.sequence)?)
            .bind(to_bytes(&header.version)?)
            .bind(bytes)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        }
        tx.commit().await.map_err(db)?;
        *used = total;
        self.head.send_replace(self.read_head().await?);
        Ok(())
    }
}

async fn snapshot(pool: &SqlitePool, target: &Path, replace: bool) -> Result<()> {
    if target.exists() {
        if !replace {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "The backup file already exists.",
            ));
        }
        std::fs::remove_file(target).map_err(io)?;
    }
    sqlx::query("VACUUM INTO ?")
        .bind(target.to_string_lossy().into_owned())
        .execute(pool)
        .await
        .map_err(db)?;
    restrict(target, 0o600)
}
