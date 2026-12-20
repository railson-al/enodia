//! Sync with the user's server or other devices: setup, pairing, the background loop and what
//! the UI shows about them.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use enodia_core::{
    Error, ErrorCode, Result,
    domain::{
        Credential, Environment, Group, Host, Identity, KnownHost, RecordKind, Snippet,
        WorkspaceLayout,
    },
};
use enodia_p2p::{Address, PairingHost, pairing_connect};
use enodia_protocol::api::{RegisteredDevice, ServerInfo};
use enodia_sync::{
    Conflict, DeviceIdentity, SyncEngine, SyncReport,
    pairing::{self, Channel, PairingCode, Request},
};
use serde::Serialize;
use tokio::sync::{broadcast, oneshot};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Client, ClientEvent, Inner,
    peers::{Hold, PeersStatus},
    server::{Http, Mailbox, ServerClient},
};

const SERVER: &str = "sync_server";
const SERVER_CONTEXT: &str = "enodia/setting/v1/sync_server";
/// Cursor name of the server in the sync engine.
const REMOTE: &str = "server";
/// Same as the life of a mailbox on the server.
const CODE_LIFE: Duration = Duration::from_secs(600);
const HANDSHAKE: Duration = Duration::from_secs(15);
const MIN_RETRY: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(300);
/// A server that reports news faster than this, twice in a row, waits
/// `MIN_RETRY` before the next sync.
const QUICK_NEWS: Duration = Duration::from_secs(1);
/// How long a device the server knows may stay outside the group. An
/// invitation registers the new device on the server before the group hears
/// of it, and the other devices learn about it at their next sync.
const STRAY_GRACE: Duration = Duration::from_secs(30 * 60);

pub(crate) struct SyncState {
    pub engine: SyncEngine,
    /// Signed-in connection. It holds device keys, so locking drops it.
    server: Mutex<Option<Arc<ServerClient>>>,
    status: Mutex<Status>,
    pairing: Mutex<Pairing>,
    /// One exchange with the server at a time.
    running: tokio::sync::Mutex<()>,
    /// Active server devices outside the group, and when they were first seen.
    strays: Mutex<HashMap<Uuid, Instant>>,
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
    /// Direct sync with the other devices, if it is on.
    pub peers: Option<PeersStatus>,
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
        address: String,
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

pub(crate) fn now() -> u64 {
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
            strays: Mutex::default(),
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
        let others: Vec<Uuid> = engine
            .iter()
            .flat_map(|engine| {
                let members = engine.members.iter();
                members.filter(|m| m.revoked.is_none() && m.device.id != engine.device_id)
            })
            .map(|member| member.device.id)
            .collect();
        Ok(SyncOverview {
            peers: self.peers_status(&others).await?,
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
        self.peers_disable().await?;
        self.engine().disable().await?;
        self.inner.store.delete_setting(SERVER).await?;
        self.inner.sync.forget_server();
        *lock(&self.inner.sync.status) = Status::default();
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    /// Exchanges changes now and reports the outcome.
    pub async fn sync_now(&self) -> Result<()> {
        // Wakes the tasks that follow the other devices.
        self.emit(ClientEvent::SyncRequested);
        if self.server_url().await?.is_none() && self.peers_config().await?.is_some() {
            return Ok(());
        }
        self.sync_server().await
    }

    async fn sync_server(&self) -> Result<()> {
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
        self.spread(&report.received);
        Ok(())
    }

    async fn exchange(&self) -> Result<(SyncReport, ServerInfo)> {
        let server = self.server().await?;
        let info = server.info().await?;
        self.align_devices(&server).await?;
        // Revoke at the server only after the push: a device revoked there may
        // revoke this one back once, and by then the group must already hold
        // the signed Revoke that names it.
        let synced = enodia_sync::sync(self.engine(), REMOTE, &*server).await;
        self.revoke_at_server(&server).await?;
        let report = synced?;
        if report.received.members_changed {
            self.align_devices(&server).await?;
            self.revoke_at_server(&server).await?;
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
            if !known.iter().any(|d| d.id == member.device.id) {
                server.add_device(&member.device).await?;
                // Never leave a revoked member active, not even for one push.
                if member.revoked.is_some() {
                    server.revoke(member.device.id).await?;
                }
            }
        }
        Ok(())
    }

    /// Revokes at the server the members the group revoked, then the devices
    /// the group never admitted: a device could register others before it was
    /// revoked and keep its access through them. Revoked members go first, so
    /// that the devices they registered can no longer contest their removal.
    async fn revoke_at_server(&self, server: &ServerClient) -> Result<()> {
        let Some(status) = self.engine().status().await? else {
            return Ok(());
        };
        let known = server.devices().await?;
        for member in &status.members {
            let active = known.iter().any(|d| d.id == member.device.id && !d.revoked);
            if member.revoked.is_some() && active {
                server.revoke(member.device.id).await?;
            }
        }
        if !status.revoked {
            let members: HashSet<Uuid> = status.members.iter().map(|m| m.device.id).collect();
            let overdue = {
                let mut strays = lock(&self.inner.sync.strays);
                overdue_strays(&known, &members, &mut strays, Instant::now())
            };
            for id in overdue {
                server.revoke(id).await?;
            }
        }
        Ok(())
    }

    pub async fn revoke_device(&self, id: Uuid) -> Result<()> {
        self.engine().revoke(id).await?;
        // Other devices keep trusting it until they hear from this one.
        if self.server_url().await?.is_some() {
            let _ = self.sync_server().await;
        }
        self.emit(ClientEvent::SyncRequested);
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

    /// Shows a one-use code and waits for the device that enters it. The
    /// new device receives the whole library, so the user proves presence
    /// first, as for a key export.
    pub async fn pairing_invite(&self, password: Option<Zeroizing<String>>) -> Result<()> {
        self.reauthenticate(password).await?;
        if self.server_url().await?.is_some() {
            return self.invite_by_server().await;
        }
        let config = self.peers_config().await?.ok_or_else(no_server)?;
        let relay = config.relay()?;
        let client = self.clone();
        self.run_pairing(async move {
            let cancel = lock(&client.inner.sync.pairing).cancel.clone();
            let code = PairingCode::generate()?;
            let hold = client.hold_node().await;
            let host = PairingHost::open(&code, config.port, relay).await?;
            let host = ClosePairing(Some((host, hold)));
            client.show_code(&cancel, host.address(), &code);
            // Anyone on the network can connect, but only the device with the
            // code gets past the first message. Failures from others do not
            // end the pairing; the life of the code bounds it.
            let (request, end) = loop {
                let channel = host.accept().await?;
                let end = channel.connection();
                let shake = pairing::invite(&code, channel);
                if let Ok(Ok(request)) = tokio::time::timeout(HANDSHAKE, shake).await {
                    break (request, end);
                }
            };
            let request = match client.ask(&cancel, request).await {
                Ok(request) => request,
                Err(error) => {
                    end.delivered().await;
                    return Err(error);
                }
            };
            let welcome = client
                .engine()
                .add_device(request.device.clone(), &request.name)
                .await?;
            request.accept(&welcome).await?;
            end.delivered().await;
            Ok(())
        });
        Ok(())
    }

    fn show_code(&self, cancel: &CancellationToken, address: String, code: &PairingCode) {
        self.set_pairing(
            cancel,
            PairingState::Waiting {
                address,
                code: code.reveal().to_string(),
            },
        );
    }

    /// Waits until the user compared the short codes. Tells the other device
    /// if they refuse.
    async fn ask<C: Channel>(
        &self,
        cancel: &CancellationToken,
        request: Request<C>,
    ) -> Result<Request<C>> {
        let (decision, answer) = oneshot::channel();
        lock(&self.inner.sync.pairing).decision = Some(decision);
        self.set_pairing(
            cancel,
            PairingState::Compare {
                short_code: request.short_code.clone(),
                device: Some(request.name.clone()),
            },
        );
        if answer.await.unwrap_or(false) {
            return Ok(request);
        }
        request.refuse().await?;
        Err(Error::new(ErrorCode::Cancelled, "You refused this device."))
    }

    async fn invite_by_server(&self) -> Result<()> {
        let server = self.server().await?;
        let client = self.clone();
        self.run_pairing(async move {
            let cancel = lock(&client.inner.sync.pairing).cancel.clone();
            let code = PairingCode::generate()?;
            let id = code.mailbox()?;
            server.open_mailbox(&id).await?;
            let closing = CloseMailbox(Some((server.clone(), id.clone())));
            client.show_code(&cancel, server.url().to_owned(), &code);
            let request = pairing::invite(&code, server.mailbox(id)).await?;
            let outcome = client.ask(&cancel, request).await;
            // The other side needs the mailbox to read the answer.
            closing.keep();
            let request = outcome?;
            server.add_device(&request.device).await?;
            let welcome = client
                .engine()
                .add_device(request.device.clone(), &request.name)
                .await?;
            request.accept(&welcome).await
        });
        Ok(())
    }

    /// Asks a device that shows `code` to let this one in. `address` is the
    /// one it shows: its server, or where it can be reached directly.
    pub async fn pairing_join(&self, address: &str, code: &str, device_name: &str) -> Result<()> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        if self.engine().is_enabled().await? {
            return Err(Error::invalid("Sync is already set up on this device."));
        }
        let address = address.trim();
        let code = PairingCode::parse(code)?;
        let identity = DeviceIdentity::generate(device_name)?;
        let client = self.clone();
        if address.starts_with("http://") || address.starts_with("https://") {
            let http = Http::new(address)?;
            self.run_pairing(async move {
                let mailbox = Mailbox::new(http.clone(), code.mailbox()?, false);
                client.enter(&code, identity, mailbox).await?;
                client.save_server_url(http.url()).await?;
                client.inner.sync.forget_server();
                Ok(())
            });
        } else {
            let address: Address = address.parse()?;
            self.run_pairing(async move {
                let channel = pairing_connect(&code, &address).await?;
                let host = client.enter(&code, identity, channel).await?;
                client
                    .change_peers(true, |config| config.know(host, &address))
                    .await?;
                Ok(())
            });
        }
        Ok(())
    }

    /// Joins the group and returns the device that let this one in.
    async fn enter(
        &self,
        code: &PairingCode,
        identity: DeviceIdentity,
        channel: impl Channel,
    ) -> Result<Uuid> {
        let cancel = lock(&self.inner.sync.pairing).cancel.clone();
        let joining = pairing::join(code, &identity, channel).await?;
        self.set_pairing(
            &cancel,
            PairingState::Compare {
                short_code: joining.short_code.clone(),
                device: None,
            },
        );
        let welcome = joining.finish().await?;
        let host = welcome.added_by(identity.id);
        self.engine().join(identity, welcome).await?;
        host.ok_or_else(|| Error::internal("The invitation names no device."))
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
            let mut quick = 0_u32;
            loop {
                let Some(client) = upgrade(&weak) else { return };
                let ready = client.inner.vault.is_unlocked()
                    && matches!(client.inner.store.setting(SERVER).await, Ok(Some(_)));
                let result = if ready {
                    Some(client.sync_server().await)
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
                        let started = Instant::now();
                        tokio::select! {
                            alive = relevant(&mut events, true) => {
                                quick = 0;
                                alive
                            }
                            waited = server.changed(cursor) => {
                                // A server that answers at once every time
                                // would keep this device syncing nonstop.
                                quick = if started.elapsed() < QUICK_NEWS { quick + 1 } else { 0 };
                                if waited.is_err() || quick > 1 {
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

/// Active server devices outside the group that stayed so for `STRAY_GRACE`.
/// `seen` remembers when each was first noticed and forgets the others.
fn overdue_strays(
    known: &[RegisteredDevice],
    members: &HashSet<Uuid>,
    seen: &mut HashMap<Uuid, Instant>,
    now: Instant,
) -> Vec<Uuid> {
    let strays: HashSet<Uuid> = known
        .iter()
        .filter(|d| !d.revoked && !members.contains(&d.id))
        .map(|d| d.id)
        .collect();
    seen.retain(|id, _| strays.contains(id));
    let mut overdue: Vec<Uuid> = strays
        .into_iter()
        .filter(|id| now.saturating_duration_since(*seen.entry(*id).or_insert(now)) >= STRAY_GRACE)
        .collect();
    overdue.sort_unstable();
    overdue
}

pub(crate) fn upgrade(weak: &Weak<Inner>) -> Option<Client> {
    weak.upgrade().map(|inner| Client { inner })
}

/// Waits for something worth a sync. Returns `false` once the client is gone.
pub(crate) async fn relevant(events: &mut broadcast::Receiver<ClientEvent>, edits: bool) -> bool {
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

/// Frees the network port before direct sync takes it back.
struct ClosePairing(Option<(PairingHost, Hold)>);

impl ClosePairing {
    fn address(&self) -> String {
        self.0
            .as_ref()
            .map_or_else(String::new, |(host, _)| host.address().to_string())
    }

    async fn accept(&self) -> Result<enodia_p2p::PairingChannel> {
        match &self.0 {
            Some((host, _)) => host.accept().await,
            None => Err(Error::cancelled()),
        }
    }
}

impl Drop for ClosePairing {
    fn drop(&mut self) {
        if let Some((host, hold)) = self.0.take() {
            tokio::spawn(async move {
                host.close().await;
                drop(hold);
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
                (
                    "Environment",
                    match h.environment {
                        Environment::None => String::new(),
                        other => format!("{other:?}"),
                    },
                ),
                ("Icon", h.icon.unwrap_or_default()),
                ("Color", h.color.unwrap_or_default()),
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn device(id: Uuid, revoked: bool) -> RegisteredDevice {
        RegisteredDevice { id, revoked }
    }

    #[test]
    fn server_devices_outside_the_group_are_revoked_after_a_grace() {
        let (member, stray, gone) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let members = HashSet::from([member]);
        let known = [
            device(member, false),
            device(stray, false),
            device(gone, true),
        ];
        let mut seen = HashMap::new();
        let start = Instant::now();
        // An invitation in progress has time to reach the group.
        assert!(overdue_strays(&known, &members, &mut seen, start).is_empty());
        let almost = start + STRAY_GRACE - Duration::from_secs(1);
        assert!(overdue_strays(&known, &members, &mut seen, almost).is_empty());
        let later = start + STRAY_GRACE;
        assert_eq!(overdue_strays(&known, &members, &mut seen, later), [stray]);
        // Once it joined, it is forgotten; members and revoked ones never count.
        let joined = HashSet::from([member, stray]);
        assert!(overdue_strays(&known, &joined, &mut seen, later).is_empty());
        assert!(seen.is_empty());
        // Leaving and coming back starts a new grace.
        assert!(overdue_strays(&known, &members, &mut seen, later).is_empty());
    }
}
