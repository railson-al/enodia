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
/// Set once every log row written before the `control` column is classified.
const CONTROL_CLASSIFIED: &str = "log_control_classified";

/// What a registered device may still do at the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Active,
    /// Revoked by another device that is still active. It may sign in only to
    /// revoke that device back, so a mutual revocation leaves both revoked.
    Contest {
        revoker: Uuid,
    },
}

/// A device as the operator sees it.
pub struct DeviceRecord {
    pub id: Uuid,
    pub revoked: bool,
    pub added_by: Option<Uuid>,
    pub revoked_by: Option<Uuid>,
}

/// Decides [`Access`]. A device revoked by itself or by the operator has
/// none. One revoked by another device may contest while that device is
/// active, unless the device that registered it was revoked: a device that
/// a revoked device registered must not outlive it by striking back.
const ACCESS: &str = "
    SELECT d.revoked, d.revoked_by,
           COALESCE(r.revoked = 0, 0) AS revoker_active,
           (d.added_by IS NULL OR COALESCE(a.revoked = 0, 0)) AS adder_active
    FROM devices d
    LEFT JOIN devices r ON r.id = d.revoked_by
    LEFT JOIN devices a ON a.id = d.added_by
    WHERE d.id = ?";

async fn access<'e>(executor: impl sqlx::SqliteExecutor<'e>, id: Uuid) -> Result<Option<Access>> {
    let Some(row) = sqlx::query(ACCESS)
        .bind(id.as_bytes().as_slice())
        .fetch_optional(executor)
        .await
        .map_err(db)?
    else {
        return Ok(None);
    };
    if !row.try_get::<bool, _>("revoked").map_err(db)? {
        return Ok(Some(Access::Active));
    }
    let revoker = optional_id(row.try_get("revoked_by").map_err(db)?)?;
    let contest = row.try_get::<bool, _>("revoker_active").map_err(db)?
        && row.try_get::<bool, _>("adder_active").map_err(db)?;
    Ok(revoker
        .filter(|revoker| contest && *revoker != id)
        .map(|revoker| Access::Contest { revoker }))
}

fn optional_id(bytes: Option<Vec<u8>>) -> Result<Option<Uuid>> {
    bytes
        .map(|bytes| Uuid::from_slice(&bytes).map_err(|_| unreadable()))
        .transpose()
}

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
        classify_control(&pool).await?;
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
        self.insert_device(device, None).await?;
        std::fs::remove_file(self.directory.join(SETUP)).map_err(io)
    }

    // Devices

    /// Registers a device on behalf of `by`, which is remembered.
    pub async fn add_device(&self, device: &Device, by: Uuid) -> Result<()> {
        let _writer = self.used.lock().await;
        self.insert_device(device, Some(by)).await
    }

    async fn insert_device(&self, device: &Device, added_by: Option<Uuid>) -> Result<()> {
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
        sqlx::query("INSERT INTO devices (id, keys, added_by) VALUES (?, ?, ?)")
            .bind(device.id.as_bytes().as_slice())
            .bind(keys)
            .bind(added_by.map(|id| id.as_bytes().to_vec()))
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

    /// Keys of a device that may sign in, and what it may do.
    pub async fn sign_in_device(&self, id: Uuid) -> Result<Option<(Device, Access)>> {
        let Some(access) = access(&self.pool, id).await? else {
            return Ok(None);
        };
        Ok(self.device(id).await?.map(|(device, _)| (device, access)))
    }

    /// Every device with who registered and who revoked it.
    pub async fn device_records(&self) -> Result<Vec<DeviceRecord>> {
        sqlx::query("SELECT id, revoked, added_by, revoked_by FROM devices ORDER BY rowid")
            .fetch_all(&self.pool)
            .await
            .map_err(db)?
            .iter()
            .map(|row| {
                Ok(DeviceRecord {
                    id: Uuid::from_slice(row.try_get("id").map_err(db)?)
                        .map_err(|_| unreadable())?,
                    revoked: row.try_get("revoked").map_err(db)?,
                    added_by: optional_id(row.try_get("added_by").map_err(db)?)?,
                    revoked_by: optional_id(row.try_get("revoked_by").map_err(db)?)?,
                })
            })
            .collect()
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

    /// Revokes a device for good. `by` is the device that asked, or `None`
    /// for the operator. The first revocation is the one remembered.
    pub async fn revoke(&self, id: Uuid, by: Option<Uuid>) -> Result<()> {
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM devices WHERE id = ?)")
            .bind(id.as_bytes().as_slice())
            .fetch_one(&mut *tx)
            .await
            .map_err(db)?;
        if !exists {
            return Err(Error::not_found("Device"));
        }
        sqlx::query("UPDATE devices SET revoked = 1, revoked_by = ? WHERE id = ? AND revoked = 0")
            .bind(by.map(|by| by.as_bytes().to_vec()))
            .bind(id.as_bytes().as_slice())
            .execute(&mut *tx)
            .await
            .map_err(db)?;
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
        if access(&mut *tx, device).await?.is_none() {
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

    /// The device behind a token, and what it may do now.
    pub async fn token_device(&self, token: &str) -> Result<Option<(Uuid, Access)>> {
        let id: Option<Vec<u8>> =
            sqlx::query_scalar("SELECT device_id FROM tokens WHERE hash = ? AND expires_at > ?")
                .bind(hash(token))
                .bind(now())
                .fetch_optional(&self.pool)
                .await
                .map_err(db)?;
        let Some(id) = optional_id(id)? else {
            return Ok(None);
        };
        Ok(access(&self.pool, id).await?.map(|access| (id, access)))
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
        let mut accepted = Vec::with_capacity(envelopes.len());
        for envelope in envelopes {
            let author = self.device(envelope.header.device_id).await?;
            let (author, revoked) =
                author.ok_or_else(|| Error::invalid("A change comes from an unknown device."))?;
            envelope.verify(&author.signing)?;
            // A revoked device must not feed changes through the server, not
            // even through another device. Devices may still send its older
            // changes again, so they are dropped rather than refused.
            accepted.push(!revoked);
        }
        let mut used = self.used.lock().await;
        let mut total = *used;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
        for (envelope, _) in envelopes.iter().zip(accepted).filter(|(_, ok)| *ok) {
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
                // Control envelopes are never compacted, and never make a
                // record obsolete, whatever entity id they carry.
                let rows = sqlx::query(
                    "SELECT position, version, LENGTH(envelope) AS size FROM log
                     WHERE entity_id = ? AND control = 0",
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
                "INSERT INTO log (op_id, entity_id, device_id, sequence, version, envelope, control)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(header.op_id.as_bytes().as_slice())
            .bind(header.entity_id.as_bytes().as_slice())
            .bind(header.device_id.as_bytes().as_slice())
            .bind(signed(header.sequence)?)
            .bind(to_bytes(&header.version)?)
            .bind(bytes)
            .bind(header.control)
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

/// Marks the control envelopes stored before the log had a `control` column,
/// once. Only headers are read; the server still opens nothing.
async fn classify_control(pool: &SqlitePool) -> Result<()> {
    let done: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM meta WHERE name = ?)")
        .bind(CONTROL_CLASSIFIED)
        .fetch_one(pool)
        .await
        .map_err(db)?;
    if done {
        return Ok(());
    }
    let mut control = Vec::new();
    let mut rows = sqlx::query("SELECT position, envelope FROM log").fetch(pool);
    while let Some(row) = futures_util::TryStreamExt::try_next(&mut rows)
        .await
        .map_err(db)?
    {
        let envelope: Vec<u8> = row.try_get("envelope").map_err(db)?;
        // An entry that cannot be read stays as it was.
        if from_bytes::<Envelope>(&envelope).is_ok_and(|envelope| envelope.header.control) {
            control.push(row.try_get::<i64, _>("position").map_err(db)?);
        }
    }
    drop(rows);
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(db)?;
    for position in control {
        sqlx::query("UPDATE log SET control = 1 WHERE position = ?")
            .bind(position)
            .execute(&mut *tx)
            .await
            .map_err(db)?;
    }
    sqlx::query("INSERT INTO meta (name, value) VALUES (?, x'01')")
        .bind(CONTROL_CLASSIFIED)
        .execute(&mut *tx)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use ed25519_dalek::SigningKey;
    use enodia_protocol::{Epoch, Header, SCHEMA};

    use super::*;

    fn envelope(key: &SigningKey, device: Uuid, sequence: u64, control: bool) -> Envelope {
        let mut version = VersionVector::default();
        version.set(device, sequence);
        let header = Header {
            op_id: Uuid::new_v4(),
            entity_id: Uuid::from_u128(7),
            control,
            device_id: device,
            sequence,
            version,
            epoch: Epoch {
                number: 1,
                id: Uuid::from_u128(1),
            },
            schema: SCHEMA,
        };
        Envelope::sign(header, vec![1; 10], key).unwrap()
    }

    /// A log written by the previous version keeps its control envelopes.
    #[tokio::test]
    async fn upgrading_classifies_the_control_envelopes_already_stored() {
        let dir = tempfile::tempdir().unwrap();
        let key = SigningKey::from_bytes(&[1; 32]);
        let device = Device {
            id: Uuid::from_u128(1),
            signing: key.verifying_key().to_bytes(),
            exchange: [1; 32],
        };
        let control = envelope(&key, device.id, 1, true);
        {
            let options = SqliteConnectOptions::new()
                .filename(dir.path().join(DATABASE))
                .create_if_missing(true);
            let pool = SqlitePool::connect_with(options).await.unwrap();
            MIGRATOR.run_to(1, &pool).await.unwrap();
            sqlx::query("INSERT INTO devices (id, keys) VALUES (?, ?)")
                .bind(device.id.as_bytes().as_slice())
                .bind(to_bytes(&device).unwrap())
                .execute(&pool)
                .await
                .unwrap();
            let header = &control.header;
            sqlx::query(
                "INSERT INTO log (op_id, entity_id, device_id, sequence, version, envelope)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(header.op_id.as_bytes().as_slice())
            .bind(header.entity_id.as_bytes().as_slice())
            .bind(device.id.as_bytes().as_slice())
            .bind(1_i64)
            .bind(to_bytes(&header.version).unwrap())
            .bind(to_bytes(&control).unwrap())
            .execute(&pool)
            .await
            .unwrap();
            pool.close().await;
        }

        let store = ServerStore::open(dir.path()).await.unwrap();
        let record = envelope(&key, device.id, 2, false);
        store
            .push(std::slice::from_ref(&record), u64::MAX)
            .await
            .unwrap();
        assert_eq!(store.pull(0).await.unwrap().envelopes, [control, record]);
        let records = store.device_records().await.unwrap();
        assert_eq!((records[0].added_by, records[0].revoked_by), (None, None));
    }
}
