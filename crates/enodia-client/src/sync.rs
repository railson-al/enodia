//! Sync with the user's server: setup, pairing, the background loop and what
//! the UI shows about them.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Credential, Group, Host, Identity, KnownHost, RecordKind, Snippet, WorkspaceLayout},
};
use enodia_protocol::api::ServerInfo;
use enodia_sync::{
    Conflict, DeviceIdentity, SyncEngine, SyncReport,
    pairing::{self, PairingCode},
};
use serde::Serialize;
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Client, ClientEvent, Inner,
    server::{Http, Mailbox, ServerClient},
};

const SERVER: &str = "sync_server";
const SERVER_CONTEXT: &str = "enodia/setting/v1/sync_server";
/// Cursor name of the server in the sync engine.
const REMOTE: &str = "server";
/// Same as the life of a mailbox on the server.
const CODE_LIFE: Duration = Duration::from_secs(600);
const MIN_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(300);

pub(crate) struct SyncState {
    pub engine: SyncEngine,
    /// Signed-in connection. It holds device keys, so locking drops it.
    server: Mutex<Option<Arc<ServerClient>>>,
    status: Mutex<Status>,
    pairing: Mutex<Pairing>,
    /// One exchange with the server at a time.
    running: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone, Default)]
struct Status {
    syncing: bool,
    error: Option<Error>,
    last_synced_at: Option<u64>,
    rejected: usize,
    waiting: usize,
    rewound: bool,
    info: Option<ServerInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncOverview {
    pub enabled: bool,
    /// This device was revoked by another one.
    pub revoked: bool,
    pub devices: Vec<DeviceInfo>,
    pub server: Option<ServerStatus>,
    pub conflicts: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub id: Uuid,
    pub name: String,
    pub is_this: bool,
    pub revoked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatus {
    pub url: String,
    pub syncing: bool,
    pub error: Option<Error>,
    /// Seconds since the Unix epoch, for this run of the app.
    pub last_synced_at: Option<u64>,
    /// Changes refused because they were forged, altered or replayed.
    pub rejected: usize,
    /// Changes that wait for a key or a newer version of the app.
    pub waiting: usize,
    /// The server lost or replaced its data and was filled again.
    pub rewound: bool,
    pub relay: bool,
    pub managed_sessions: bool,
}

/// What the pairing dialog shows.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum PairingState {
    #[default]
    Idle,
    Starting,
    /// Inviting: the other device must enter the address and this code.
    Waiting {
        url: String,
        code: String,
    },
    /// Both screens must show the same short code.
    Compare {
        short_code: String,
        /// Device asking to join. `None` on the joining side, which waits.
        device: Option<String>,
    },
    Finished,
    Failed {
        error: Error,
    },
}

#[derive(Default)]
struct Pairing {
    state: PairingState,
    decision: Option<oneshot::Sender<bool>>,
    cancel: CancellationToken,
}

#[derive(Debug, Clone, Serialize)]
pub struct ConflictInfo {
    pub id: Uuid,
    pub kind: RecordKind,
    pub title: String,
    /// Credentials and host identities deserve a closer look.
    pub sensitive: bool,
    pub current: VersionInfo,
    pub others: Vec<VersionInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VersionInfo {
    /// `None` for the version in use on this device.
    pub op_id: Option<Uuid>,
    pub device: Option<String>,
    pub deleted: bool,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Field {
    pub label: &'static str,
    pub value: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl SyncState {
    pub fn new(engine: SyncEngine) -> Self {
        Self {
            engine,
            server: Mutex::default(),
            status: Mutex::default(),
            pairing: Mutex::default(),
            running: tokio::sync::Mutex::default(),
        }
    }

    pub fn forget_server(&self) {
        *lock(&self.server) = None;
    }
}

fn no_server() -> Error {
    Error::invalid("This device is not connected to a server. Set one up in Sync & Devices.")
}

impl Client {
    fn engine(&self) -> &SyncEngine {
        &self.inner.sync.engine
    }

    async fn server_url(&self) -> Result<Option<String>> {
        let Some(sealed) = self.inner.store.setting(SERVER).await? else {
            return Ok(None);
        };
        let plain = self.inner.vault.open(SERVER_CONTEXT, &sealed)?;
        String::from_utf8(plain.to_vec())
            .map(Some)
            .map_err(|_| Error::storage("A stored setting could not be read."))
    }

    async fn save_server_url(&self, url: &str) -> Result<()> {
        let sealed = self.inner.vault.seal(SERVER_CONTEXT, url.as_bytes())?;
        self.inner.store.set_setting(SERVER, &sealed).await
    }

    /// The configured server, signed in with this device's key on demand.
    pub(crate) async fn server(&self) -> Result<Arc<ServerClient>> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        if let Some(server) = &*lock(&self.inner.sync.server) {
            return Ok(server.clone());
        }
        let url = self.server_url().await?.ok_or_else(no_server)?;
        let identity = self.engine().identity().await?;
        let server = Arc::new(ServerClient::new(Http::new(&url)?, identity));
        *lock(&self.inner.sync.server) = Some(server.clone());
        Ok(server)
    }

    pub async fn sync_overview(&self) -> Result<SyncOverview> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        let engine = self.engine().status().await?;
        let status = lock(&self.inner.sync.status).clone();
        let info = status.info;
        Ok(SyncOverview {
            enabled: engine.is_some(),
            revoked: engine.as_ref().is_some_and(|s| s.revoked),
            devices: engine.map_or_else(Vec::new, |engine| {
                let this = engine.device_id;
                engine
                    .members
                    .into_iter()
                    .map(|member| DeviceInfo {
                        id: member.device.id,
                        is_this: member.device.id == this,
                        revoked: member.revoked.is_some(),
                        name: member.name,
                    })
                    .collect()
            }),
            server: self.server_url().await?.map(|url| ServerStatus {
                url,
                syncing: status.syncing,
                error: status.error,
                last_synced_at: status.last_synced_at,
                rejected: status.rejected,
                waiting: status.waiting,
                rewound: status.rewound,
                relay: info.as_ref().is_some_and(|i| i.relay),
                managed_sessions: info.as_ref().is_some_and(|i| i.managed_sessions),
            }),
            conflicts: self.engine().conflicts().await?.len(),
        })
    }

    /// Connects the first device to a new server with its setup token.
    pub async fn sync_setup(
        &self,
        url: &str,
        token: Zeroizing<String>,
        device_name: &str,
    ) -> Result<()> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        let http = Http::new(url)?;
        let fresh = !self.engine().is_enabled().await?;
        if fresh {
            self.engine().enable(device_name).await?;
        }
        let setup = async {
            let server = ServerClient::new(http, self.engine().identity().await?);
            let token = Zeroizing::new(token.trim().to_owned());
            server.bootstrap(token).await?;
            self.save_server_url(server.url()).await
        };
        if let Err(error) = setup.await {
            if fresh {
                self.engine().disable().await?;
            }
            return Err(error);
        }
        self.inner.sync.forget_server();
        self.emit(ClientEvent::SyncChanged);
        self.emit(ClientEvent::SyncRequested);
        Ok(())
    }

    /// Leaves the group and forgets the server. The library stays.
    pub async fn sync_disable(&self) -> Result<()> {
        self.pairing_cancel();
        let _running = self.inner.sync.running.lock().await;
        if let (Ok(server), Ok(identity)) = (self.server().await, self.engine().identity().await) {
            // An unreachable server must not keep the user from leaving.
            let leave = server.revoke(identity.id);
            let _ = tokio::time::timeout(Duration::from_secs(5), leave).await;
        }
        self.engine().disable().await?;
        self.inner.store.delete_setting(SERVER).await?;
        self.inner.sync.forget_server();
        *lock(&self.inner.sync.status) = Status::default();
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    /// Exchanges changes now and reports the outcome.
    pub async fn sync_now(&self) -> Result<()> {
        let _running = self.inner.sync.running.lock().await;
        lock(&self.inner.sync.status).syncing = true;
        self.emit(ClientEvent::SyncChanged);
        let result = self.exchange().await;
        let mut status = lock(&self.inner.sync.status);
        status.syncing = false;
        let outcome = match result {
            Ok((report, info)) => {
                status.error = None;
                status.last_synced_at = Some(now());
                status.rejected += report.received.rejected;
                status.waiting = report.received.quarantined;
                status.rewound |= report.rewound;
                status.info = Some(info);
                Ok(report)
            }
            Err(error) => {
                status.error = Some(error.clone());
                Err(error)
            }
        };
        drop(status);
        self.emit(ClientEvent::SyncChanged);
        let report = outcome?;
        if report.received.applied > 0 {
            self.emit(ClientEvent::LibraryChanged);
        }
        Ok(())
    }

    async fn exchange(&self) -> Result<(SyncReport, ServerInfo)> {
        let server = self.server().await?;
        let info = server.info().await?;
        self.align_devices(&server).await?;
        let report = enodia_sync::sync(self.engine(), REMOTE, &*server).await?;
        if report.received.members_changed {
            self.align_devices(&server).await?;
        }
        Ok((report, info))
    }

    /// The devices decide who belongs to the group; the server follows. It
    /// must know an author before it accepts their changes.
    async fn align_devices(&self, server: &ServerClient) -> Result<()> {
        let Some(status) = self.engine().status().await? else {
            return Ok(());
        };
        let known = server.devices().await?;
        for member in &status.members {
            let registered = known.iter().find(|d| d.id == member.device.id);
            match (registered, member.revoked) {
                (None, _) => {
                    server.add_device(&member.device).await?;
                    if member.revoked.is_some() {
                        server.revoke(member.device.id).await?;
                    }
                }
                (Some(device), Some(_)) if !device.revoked => {
                    server.revoke(member.device.id).await?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    pub async fn revoke_device(&self, id: Uuid) -> Result<()> {
        self.engine().revoke(id).await?;
        // Other devices keep trusting it until they hear from this one.
        if self.server_url().await?.is_some() {
            let _ = self.sync_now().await;
        }
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    // Pairing

    pub fn pairing(&self) -> PairingState {
        lock(&self.inner.sync.pairing).state.clone()
    }

    fn set_pairing(&self, cancel: &CancellationToken, state: PairingState) {
        let mut pairing = lock(&self.inner.sync.pairing);
        // A cancelled attempt must not change the next one.
        if !cancel.is_cancelled() {
            pairing.state = state;
            drop(pairing);
            self.emit(ClientEvent::PairingChanged);
        }
    }

    fn begin_pairing(&self) -> CancellationToken {
        let mut pairing = lock(&self.inner.sync.pairing);
        pairing.cancel.cancel();
        *pairing = Pairing {
            state: PairingState::Starting,
            ..Pairing::default()
        };
        let cancel = pairing.cancel.clone();
        drop(pairing);
        self.emit(ClientEvent::PairingChanged);
        cancel
    }

    pub fn pairing_cancel(&self) {
        let mut pairing = lock(&self.inner.sync.pairing);
        pairing.cancel.cancel();
        *pairing = Pairing::default();
        drop(pairing);
        self.emit(ClientEvent::PairingChanged);
    }

    /// The user compared the codes on both screens.
    pub fn pairing_decide(&self, accept: bool) -> Result<()> {
        let decision = lock(&self.inner.sync.pairing).decision.take();
        decision
            .and_then(|decision| decision.send(accept).ok())
            .ok_or_else(|| Error::invalid("This pairing already ended."))
    }

    fn run_pairing(&self, work: impl Future<Output = Result<()>> + Send + 'static) {
        let cancel = self.begin_pairing();
        let client = self.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                () = cancel.cancelled() => return,
                result = tokio::time::timeout(CODE_LIFE, work) => result.unwrap_or_else(|_| {
                    Err(Error::new(
                        ErrorCode::Timeout,
                        "The pairing code expired. Start again with a new one.",
                    ))
                }),
            };
            let state = match result {
                Ok(()) => PairingState::Finished,
                Err(error) => PairingState::Failed { error },
            };
            client.set_pairing(&cancel, state);
            client.emit(ClientEvent::SyncChanged);
            client.emit(ClientEvent::SyncRequested);
        });
    }

    /// Shows a one-use code and waits for the device that enters it.
    pub async fn pairing_invite(&self) -> Result<()> {
        let server = self.server().await?;
        let client = self.clone();
        self.run_pairing(async move {
            let cancel = lock(&client.inner.sync.pairing).cancel.clone();
            let code = PairingCode::generate()?;
            let id = code.mailbox()?;
            server.open_mailbox(&id).await?;
            let closing = CloseMailbox(Some((server.clone(), id.clone())));
            client.set_pairing(
                &cancel,
                PairingState::Waiting {
                    url: server.url().to_owned(),
                    code: code.reveal().to_string(),
                },
            );
            let request = pairing::invite(&code, server.mailbox(id)).await?;
            let (decision, answer) = oneshot::channel();
            lock(&client.inner.sync.pairing).decision = Some(decision);
            client.set_pairing(
                &cancel,
                PairingState::Compare {
                    short_code: request.short_code.clone(),
                    device: Some(request.name.clone()),
                },
            );
            if !answer.await.unwrap_or(false) {
                // The other side needs the mailbox to read the answer.
                closing.keep();
                request.refuse().await?;
                return Err(Error::new(ErrorCode::Cancelled, "You refused this device."));
            }
            server.add_device(&request.device).await?;
            let welcome = client
                .engine()
                .add_device(request.device.clone(), &request.name)
                .await?;
            closing.keep();
            request.accept(&welcome).await
        });
        Ok(())
    }

    /// Asks a device that shows `code` to let this one in.
    pub async fn pairing_join(&self, url: &str, code: &str, device_name: &str) -> Result<()> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        if self.engine().is_enabled().await? {
            return Err(Error::invalid("Sync is already set up on this device."));
        }
        let http = Http::new(url)?;
        let code = PairingCode::parse(code)?;
        let identity = DeviceIdentity::generate(device_name)?;
        let client = self.clone();
        self.run_pairing(async move {
            let cancel = lock(&client.inner.sync.pairing).cancel.clone();
            let mailbox = Mailbox::new(http.clone(), code.mailbox()?, false);
            let joining = pairing::join(&code, &identity, mailbox).await?;
            client.set_pairing(
                &cancel,
                PairingState::Compare {
                    short_code: joining.short_code.clone(),
                    device: None,
                },
            );
            let welcome = joining.finish().await?;
            client.save_server_url(http.url()).await?;
            client.engine().join(identity, welcome).await?;
            client.inner.sync.forget_server();
            Ok(())
        });
        Ok(())
    }

    // Conflicts

    pub async fn conflicts(&self) -> Result<Vec<ConflictInfo>> {
        let names = self.engine().status().await?.map_or_else(Vec::new, |s| {
            s.members
                .into_iter()
                .map(|m| (m.device.id, m.name))
                .collect()
        });
        Ok(self
            .engine()
            .conflicts()
            .await?
            .iter()
            .map(|conflict| describe(conflict, &names))
            .collect())
    }

    /// Keeps the version in use, or the one `keep` names. `seen` are the
    /// other versions that were on screen.
    pub async fn resolve_conflict(
        &self,
        id: Uuid,
        keep: Option<Uuid>,
        seen: &[Uuid],
    ) -> Result<()> {
        self.engine().resolve(id, keep, seen).await?;
        self.emit(ClientEvent::SyncChanged);
        self.emit(ClientEvent::LibraryChanged);
        Ok(())
    }

    // Background

    /// Syncs after local changes, when the server reports news and after
    /// unlocking. Failures wait longer each time, up to five minutes.
    pub(crate) fn spawn_sync(&self) {
        let weak = Arc::downgrade(&self.inner);
        let mut events = self.events();
        tokio::spawn(async move {
            let mut retry = MIN_RETRY;
            loop {
                let Some(client) = upgrade(&weak) else { return };
                let ready = client.inner.vault.is_unlocked()
                    && matches!(client.inner.store.setting(SERVER).await, Ok(Some(_)));
                let result = if ready {
                    Some(client.sync_now().await)
                } else {
                    None
                };
                let server = lock(&client.inner.sync.server).clone();
                let cursor = match client.inner.store.remote(REMOTE).await {
                    Ok(remote) => remote.pull,
                    Err(_) => 0,
                };
                drop(client);
                let alive = match (result, server) {
                    (Some(Ok(())), Some(server)) => {
                        retry = MIN_RETRY;
                        tokio::select! {
                            alive = relevant(&mut events, true) => alive,
                            waited = server.changed(cursor) => {
                                if waited.is_err() {
                                    tokio::time::sleep(MIN_RETRY).await;
                                }
                                true
                            }
                        }
                    }
                    (Some(Err(_)), _) => {
                        let wait = retry;
                        retry = (retry * 2).min(MAX_RETRY);
                        tokio::select! {
                            alive = relevant(&mut events, false) => alive,
                            () = tokio::time::sleep(wait) => true,
                        }
                    }
                    _ => relevant(&mut events, true).await,
                };
                if !alive {
                    return;
                }
                // Groups the changes of one action.
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        });
    }
}

fn upgrade(weak: &Weak<Inner>) -> Option<Client> {
    weak.upgrade().map(|inner| Client { inner })
}

/// Waits for something worth a sync. Returns `false` once the client is gone.
async fn relevant(events: &mut broadcast::Receiver<ClientEvent>, edits: bool) -> bool {
    loop {
        match events.recv().await {
            Ok(ClientEvent::VaultChanged | ClientEvent::SyncRequested)
            | Err(broadcast::error::RecvError::Lagged(_)) => return true,
            Ok(ClientEvent::LibraryChanged) if edits => return true,
            Ok(_) => {}
            Err(broadcast::error::RecvError::Closed) => return false,
        }
    }
}

/// Frees the code on the server if the pairing ends early.
struct CloseMailbox(Option<(Arc<ServerClient>, String)>);

impl CloseMailbox {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for CloseMailbox {
    fn drop(&mut self) {
        if let Some((server, id)) = self.0.take() {
            tokio::spawn(async move {
                let _ = server.close_mailbox(&id).await;
            });
        }
    }
}

fn describe(conflict: &Conflict, names: &[(Uuid, String)]) -> ConflictInfo {
    let current = fields(conflict.kind, conflict.current.as_deref());
    let mut others: Vec<VersionInfo> = conflict
        .others
        .iter()
        .map(|version| VersionInfo {
            op_id: Some(version.op_id),
            device: names
                .iter()
                .find(|(id, _)| *id == version.device_id)
                .map(|(_, name)| name.clone()),
            deleted: version.payload.is_none(),
            fields: fields(conflict.kind, version.payload.as_deref()),
        })
        .collect();
    // A secret is never shown, only that it is not the same.
    for (info, version) in others.iter_mut().zip(&conflict.others) {
        let secrets = (
            secret(conflict.kind, conflict.current.as_deref()),
            secret(conflict.kind, version.payload.as_deref()),
        );
        if let (Some(ours), Some(theirs)) = secrets
            && ours != theirs
            && let Some(field) = info.fields.iter_mut().find(|f| f.label == "Secret")
        {
            field.value = "Different from the one in use".into();
        }
    }
    let title = current
        .first()
        .or_else(|| others.iter().find_map(|o| o.fields.first()))
        .map_or_else(String::new, |field| field.value.clone());
    ConflictInfo {
        id: conflict.id,
        kind: conflict.kind,
        title,
        sensitive: conflict.kind.is_security_sensitive(),
        current: VersionInfo {
            op_id: None,
            device: None,
            deleted: conflict.current.is_none(),
            fields: current,
        },
        others,
    }
}

fn parse<T: serde::de::DeserializeOwned>(payload: &[u8]) -> Option<T> {
    serde_json::from_slice(payload).ok()
}

fn secret(kind: RecordKind, payload: Option<&Vec<u8>>) -> Option<Zeroizing<String>> {
    if kind != RecordKind::Identity {
        return None;
    }
    let identity: Identity = parse(payload?)?;
    Some(Zeroizing::new(match &identity.credential {
        Credential::Password { password } => password.clone(),
        Credential::Key {
            private_key,
            passphrase,
            ..
        } => format!("{private_key}\0{}", passphrase.as_deref().unwrap_or("")),
    }))
}

/// Readable, secret-free view of a record. The first field names it.
fn fields(kind: RecordKind, payload: Option<&Vec<u8>>) -> Vec<Field> {
    let Some(payload) = payload else {
        return Vec::new();
    };
    let pairs: Option<Vec<(&'static str, String)>> = match kind {
        RecordKind::Host => parse::<Host>(payload).map(|h| {
            vec![
                ("Name", h.name),
                ("Address", h.address),
                ("Port", h.port.to_string()),
                ("User", h.username),
                ("Tags", h.tags.join(", ")),
                ("Connection", format!("{:?}", h.session_mode)),
                ("Notes", h.notes),
            ]
        }),
        RecordKind::Group => parse::<Group>(payload).map(|g| vec![("Name", g.name)]),
        RecordKind::Identity => parse::<Identity>(payload).map(|identity| {
            let summary = identity.summary(0);
            let mut out = vec![("Name", summary.name)];
            if let Some(fingerprint) = summary.fingerprint {
                out.push(("Fingerprint", fingerprint));
            }
            out.push(("Secret", "Hidden".to_owned()));
            out
        }),
        RecordKind::KnownHost => parse::<KnownHost>(payload).map(|k| {
            vec![
                ("Host", format!("{}:{}", k.address, k.port)),
                ("Algorithm", k.algorithm),
                ("Fingerprint", k.fingerprint),
            ]
        }),
        RecordKind::Snippet => parse::<Snippet>(payload).map(|s| {
            vec![
                ("Title", s.title),
                ("Command", s.body),
                ("Description", s.description),
            ]
        }),
        RecordKind::Workspace => parse::<WorkspaceLayout>(payload).map(|w| {
            let tabs: Vec<_> = w.tabs.into_iter().map(|t| t.title).collect();
            vec![("Name", w.name), ("Tabs", tabs.join(", "))]
        }),
    };
    pairs
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(label, value)| Field { label, value })
        .collect()
}
