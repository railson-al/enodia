//! Direct sync: where the other devices are, the node of this one and a task
//! per device that keeps both up to date.

use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::Duration,
};

use enodia_core::{Error, ErrorCode, Result};
use enodia_p2p::{Address, Node, NodeEvent, Progress, Relay};
use enodia_protocol::{Device, from_bytes, to_bytes};
use enodia_sync::IngestReport;
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, broadcast::error::RecvError};
use tokio_util::sync::{CancellationToken, DropGuard};
use uuid::Uuid;

use crate::{
    Client, ClientEvent, Inner,
    sync::{now, relevant, upgrade},
};

const SETTING: &str = "sync_peers";
const CONTEXT: &str = "enodia/setting/v1/sync_peers";
const MIN_RETRY: Duration = Duration::from_secs(2);
const MAX_RETRY: Duration = Duration::from_secs(300);

/// Direct sync is on while this is stored.
#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Config {
    pub port: u16,
    pub relay: Option<String>,
    places: BTreeMap<Uuid, Places>,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Places {
    /// Typed by the user or taken from a pairing.
    typed: Vec<String>,
    /// Told by the devices themselves.
    seen: Vec<SocketAddr>,
}

impl Config {
    pub fn relay(&self) -> Result<Option<Relay>> {
        self.relay.as_deref().map(str::parse).transpose()
    }

    pub fn know(&mut self, device: Uuid, address: &Address) {
        self.places.entry(device).or_default().typed = address.places.clone();
        if let Some(relay) = &address.relay {
            self.relay = Some(relay.to_string());
        }
    }

    fn address(&self, device: Uuid) -> Result<Address> {
        let places = self.places.get(&device).cloned().unwrap_or_default();
        Ok(Address {
            places: places
                .typed
                .into_iter()
                .chain(places.seen.iter().map(ToString::to_string))
                .collect(),
            relay: self.relay()?,
        })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PeersStatus {
    /// False while the vault is locked or the network port is not open.
    pub listening: bool,
    pub error: Option<Error>,
    /// What another device can enter to reach this one.
    pub address: String,
    pub relay: Option<String>,
    pub peers: Vec<PeerInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PeerInfo {
    pub id: Uuid,
    /// Typed by the user.
    pub address: String,
    /// No address is known: the user has to enter one.
    pub unknown: bool,
    pub connected: bool,
    pub syncing: bool,
    pub error: Option<Error>,
    /// Seconds since the Unix epoch, for this run of the app.
    pub last_synced_at: Option<u64>,
    pub rejected: usize,
    pub waiting: usize,
}

#[derive(Clone, Default)]
struct Follow {
    syncing: bool,
    error: Option<Error>,
    last_synced_at: Option<u64>,
    rejected: usize,
    waiting: usize,
}

impl Follow {
    fn record(&mut self, report: &IngestReport) {
        self.error = None;
        self.last_synced_at = Some(now());
        self.rejected += report.rejected;
        self.waiting = report.quarantined;
    }
}

#[derive(Default)]
pub(crate) struct PeersState {
    /// One change of the stored addresses at a time.
    config: tokio::sync::Mutex<()>,
    node: Mutex<Option<Node>>,
    error: Mutex<Option<Error>>,
    followed: Mutex<HashMap<Uuid, Follow>>,
    /// A pairing uses the port meanwhile.
    held: Mutex<usize>,
    /// Held while the node starts or stops.
    lifecycle: tokio::sync::Mutex<()>,
    changed: Arc<Notify>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Gives the port back when the pairing ends, however it ends.
pub(crate) struct Hold(Weak<Inner>);

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some(client) = upgrade(&self.0) {
            *lock(&client.inner.peers.held) -= 1;
            client.inner.peers.changed.notify_one();
        }
    }
}

/// A task that follows one device. Dropping it ends the task.
struct Task {
    wake: Arc<Notify>,
    _stop: DropGuard,
}

struct Running {
    node: Node,
    progress: Progress,
    tasks: HashMap<Uuid, Task>,
    relay: Option<String>,
}

impl Client {
    pub(crate) async fn peers_config(&self) -> Result<Option<Config>> {
        let Some(sealed) = self.inner.store.setting(SETTING).await? else {
            return Ok(None);
        };
        from_bytes(&self.inner.vault.open(CONTEXT, &sealed)?).map(Some)
    }

    /// Returns whether anything changed. `create` turns direct sync on.
    pub(crate) async fn change_peers(
        &self,
        create: bool,
        change: impl FnOnce(&mut Config),
    ) -> Result<bool> {
        let _guard = self.inner.peers.config.lock().await;
        let stored = self.peers_config().await?;
        if stored.is_none() && !create {
            return Ok(false);
        }
        let mut config = stored.clone().unwrap_or_default();
        change(&mut config);
        let before = stored.map(|c| to_bytes(&c)).transpose()?;
        let after = to_bytes(&config)?;
        if before.as_ref() == Some(&after) {
            return Ok(false);
        }
        let sealed = self.inner.vault.seal(CONTEXT, &after)?;
        self.inner.store.set_setting(SETTING, &sealed).await?;
        Ok(true)
    }

    /// Turns direct sync on, as the first device of a group if there is none.
    pub async fn peers_enable(&self, device_name: &str) -> Result<()> {
        if !self.inner.vault.is_unlocked() {
            return Err(Error::locked());
        }
        if !self.inner.sync.engine.is_enabled().await? {
            self.inner.sync.engine.enable(device_name).await?;
        }
        self.change_peers(true, |_| {}).await?;
        self.inner.peers.changed.notify_one();
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    /// Stops listening and forgets the addresses. The group stays.
    pub async fn peers_disable(&self) -> Result<()> {
        let guard = self.inner.peers.config.lock().await;
        self.inner.store.delete_setting(SETTING).await?;
        drop(guard);
        lock(&self.inner.peers.followed).clear();
        self.inner.peers.changed.notify_one();
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    /// Sets the relay to use, or none.
    pub async fn peers_relay(&self, relay: Option<&str>) -> Result<()> {
        let relay = relay
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::parse::<Relay>)
            .transpose()?
            .map(|relay| relay.to_string());
        self.change_peers(false, |config| config.relay = relay)
            .await?;
        self.inner.peers.changed.notify_one();
        self.emit(ClientEvent::SyncChanged);
        Ok(())
    }

    /// Replaces the typed address of a device. An empty one leaves what the
    /// devices learn by themselves.
    pub async fn peer_address(&self, device: Uuid, text: &str) -> Result<()> {
        let address = match text.trim() {
            "" => Address::default(),
            text => text.parse::<Address>()?,
        };
        if address.relay.is_some() {
            return Err(Error::invalid("Set the relay for all devices instead."));
        }
        self.change_peers(false, |config| config.know(device, &address))
            .await?;
        self.emit(ClientEvent::SyncChanged);
        self.emit(ClientEvent::SyncRequested);
        Ok(())
    }

    pub(crate) async fn peers_status(&self, others: &[Uuid]) -> Result<Option<PeersStatus>> {
        let Some(config) = self.peers_config().await? else {
            return Ok(None);
        };
        let state = &self.inner.peers;
        let node = lock(&state.node).clone();
        let followed = lock(&state.followed).clone();
        let address = node.as_ref().map_or_else(String::new, |node| {
            let places = node.places().iter().map(ToString::to_string).collect();
            let relay = config.relay().ok().flatten();
            Address { places, relay }.to_string()
        });
        Ok(Some(PeersStatus {
            listening: node.is_some(),
            error: lock(&state.error).clone(),
            address,
            peers: others
                .iter()
                .map(|id| {
                    let follow = followed.get(id).cloned().unwrap_or_default();
                    let places = config.places.get(id).cloned().unwrap_or_default();
                    PeerInfo {
                        id: *id,
                        unknown: config.relay.is_none()
                            && places.typed.is_empty()
                            && places.seen.is_empty(),
                        address: places.typed.join(" "),
                        connected: node.as_ref().is_some_and(|n| n.is_connected(*id)),
                        syncing: follow.syncing,
                        error: follow.error,
                        last_synced_at: follow.last_synced_at,
                        rejected: follow.rejected,
                        waiting: follow.waiting,
                    }
                })
                .collect(),
            relay: config.relay,
        }))
    }

    /// Closes the node, whose port a pairing needs, until `Hold` is dropped.
    pub(crate) async fn hold_node(&self) -> Hold {
        *lock(&self.inner.peers.held) += 1;
        let hold = Hold(Arc::downgrade(&self.inner));
        let _lifecycle = self.inner.peers.lifecycle.lock().await;
        let node = lock(&self.inner.peers.node).take();
        if let Some(node) = node {
            node.stop().await;
        }
        self.inner.peers.changed.notify_one();
        hold
    }

    /// The node holds the device key, so locking stops it.
    pub(crate) fn stop_node(&self) {
        if let Some(node) = lock(&self.inner.peers.node).take() {
            tokio::spawn(async move { node.stop().await });
        }
    }

    /// Syncs with every known device in the background.
    pub(crate) fn spawn_peers(&self) {
        let weak = Arc::downgrade(&self.inner);
        let mut events = self.events();
        let changed = self.inner.peers.changed.clone();
        tokio::spawn(async move {
            let mut running: Option<Running> = None;
            let mut retry = MIN_RETRY;
            loop {
                let Some(client) = upgrade(&weak) else { break };
                let result = client.align_node(&mut running).await;
                let waiting = result.is_err();
                retry = if waiting {
                    (retry * 2).min(MAX_RETRY)
                } else {
                    MIN_RETRY
                };
                client.node_error(result.err());
                drop(client);
                tokio::select! {
                    () = changed.notified() => {}
                    event = events.recv() => match event {
                        Err(RecvError::Closed) => break,
                        Ok(ClientEvent::VaultChanged | ClientEvent::SyncChanged
                            | ClientEvent::SyncRequested) | Err(RecvError::Lagged(_)) => {}
                        Ok(_) => continue,
                    },
                    Some(event) = next(&mut running) => {
                        let Some(client) = upgrade(&weak) else { break };
                        client.node_event(&mut running, event).await;
                    }
                    () = tokio::time::sleep(retry), if waiting => {}
                }
            }
            if let Some(running) = running {
                running.node.stop().await;
            }
        });
    }

    fn node_error(&self, error: Option<Error>) {
        let mut current = lock(&self.inner.peers.error);
        let changed = current.as_ref().map(|e| &e.message) != error.as_ref().map(|e| &e.message);
        *current = error;
        drop(current);
        if changed {
            self.emit(ClientEvent::SyncChanged);
        }
    }

    /// Starts, stops or updates the node to match settings and members.
    async fn align_node(&self, running: &mut Option<Running>) -> Result<()> {
        let state = &self.inner.peers;
        let _lifecycle = state.lifecycle.lock().await;
        let wanted = self.inner.vault.is_unlocked() && *lock(&state.held) == 0;
        let config = if wanted {
            self.peers_config().await?
        } else {
            None
        };
        let members = match &config {
            Some(_) => self.inner.sync.engine.status().await?,
            None => None,
        }
        .filter(|status| !status.revoked);
        let (Some(config), Some(members)) = (config, members) else {
            if let Some(old) = running.take() {
                lock(&state.node).take();
                old.node.stop().await;
                self.emit(ClientEvent::SyncChanged);
            }
            return Ok(());
        };
        // Locking or a pairing took the node away, or the relay changed.
        let stale = lock(&state.node).is_none()
            || running.as_ref().is_some_and(|r| r.relay != config.relay);
        if stale && let Some(old) = running.take() {
            lock(&state.node).take();
            old.node.stop().await;
        }
        let current = match running {
            Some(current) => current,
            None => running.insert(self.start_node(&config).await?),
        };
        let active: HashMap<Uuid, Device> = members
            .members
            .into_iter()
            .filter(|m| m.revoked.is_none() && m.device.id != members.device_id)
            .map(|m| (m.device.id, m.device))
            .collect();
        current.tasks.retain(|id, _| {
            let stays = active.contains_key(id);
            if !stays {
                current.node.disconnect(*id);
                lock(&state.followed).remove(id);
            }
            stays
        });
        for (id, device) in active {
            if !current.tasks.contains_key(&id) {
                let seen = config.places.get(&id).map(|p| p.seen.clone());
                current.node.remember(id, seen.unwrap_or_default());
                current.tasks.insert(id, self.follow(&current.node, device));
            }
        }
        Ok(())
    }

    async fn start_node(&self, config: &Config) -> Result<Running> {
        let engine = self.inner.sync.engine.clone();
        let relay = config.relay()?;
        let started = match Node::start(engine.clone(), config.port, relay.as_ref()).await {
            // Another program took the port. Peers learn the new one when
            // this device reaches them.
            Err(_) if config.port != 0 => Node::start(engine, 0, relay.as_ref()).await,
            started => started,
        };
        let (node, progress) = started?;
        if config.port == 0 {
            let port = node.port();
            self.change_peers(false, |c| c.port = port).await?;
        }
        *lock(&self.inner.peers.node) = Some(node.clone());
        self.emit(ClientEvent::SyncChanged);
        Ok(Running {
            node,
            progress,
            tasks: HashMap::new(),
            relay: config.relay.clone(),
        })
    }

    async fn node_event(&self, running: &mut Option<Running>, event: NodeEvent) {
        let Some(running) = running else { return };
        match event {
            NodeEvent::Connected(id) | NodeEvent::Disconnected(id) => {
                if let Some(task) = running.tasks.get(&id) {
                    task.wake.notify_one();
                }
            }
            NodeEvent::Seen(seen) => {
                let Ok(own) = self.inner.sync.engine.identity().await else {
                    return;
                };
                let node = &running.node;
                let tasks = &running.tasks;
                let learned = self.change_peers(false, |config| {
                    for (id, places) in seen {
                        if id != own.id && tasks.contains_key(&id) && !places.is_empty() {
                            node.remember(id, places.clone());
                            config.places.entry(id).or_default().seen = places;
                        }
                    }
                });
                if !matches!(learned.await, Ok(true)) {
                    return;
                }
            }
            NodeEvent::Received(id, report) => {
                if let Some(follow) = lock(&self.inner.peers.followed).get_mut(&id) {
                    follow.record(&report);
                }
                self.spread(&report);
            }
        }
        self.emit(ClientEvent::SyncChanged);
    }

    /// New changes are shown here and offered to the other devices.
    pub(crate) fn spread(&self, report: &IngestReport) {
        if report.applied > 0 {
            self.emit(ClientEvent::LibraryChanged);
        }
        if report.applied + report.conflicts > 0 || report.members_changed {
            self.emit(ClientEvent::SyncRequested);
        }
    }

    fn follow(&self, node: &Node, device: Device) -> Task {
        let stop = CancellationToken::new();
        let wake = Arc::new(Notify::new());
        let task = Task {
            wake: wake.clone(),
            _stop: stop.clone().drop_guard(),
        };
        let weak = Arc::downgrade(&self.inner);
        let mut events = self.events();
        let node = node.clone();
        lock(&self.inner.peers.followed)
            .entry(device.id)
            .or_default();
        tokio::spawn(stop.run_until_cancelled_owned(async move {
            let mut retry = MIN_RETRY;
            loop {
                let Some(client) = upgrade(&weak) else { return };
                let ok = client.sync_peer(&node, &device).await;
                drop(client);
                let wait = if ok { MAX_RETRY } else { retry };
                retry = if ok {
                    MIN_RETRY
                } else {
                    (retry * 2).min(MAX_RETRY)
                };
                tokio::select! {
                    alive = relevant(&mut events, ok) => if !alive { return },
                    () = wake.notified() => {}
                    () = tokio::time::sleep(wait) => {}
                }
                // Groups the changes of one action.
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
        }));
        task
    }

    async fn sync_peer(&self, node: &Node, device: &Device) -> bool {
        let update = |change: &dyn Fn(&mut Follow)| {
            if let Some(follow) = lock(&self.inner.peers.followed).get_mut(&device.id) {
                change(follow);
            }
            self.emit(ClientEvent::SyncChanged);
        };
        update(&|follow| follow.syncing = true);
        let result = async {
            let config = self.peers_config().await?.unwrap_or_default();
            node.sync(device, &config.address(device.id)?).await
        }
        .await;
        match result {
            Ok(report) => {
                update(&|follow| {
                    follow.syncing = false;
                    follow.record(&report.received);
                });
                self.spread(&report.received);
                true
            }
            Err(error) => {
                update(&|follow| {
                    follow.syncing = false;
                    follow.error = Some(error.clone());
                });
                error.code == ErrorCode::VaultLocked
            }
        }
    }
}

async fn next(running: &mut Option<Running>) -> Option<NodeEvent> {
    match running {
        Some(running) => running.progress.recv().await,
        None => std::future::pending().await,
    }
}
