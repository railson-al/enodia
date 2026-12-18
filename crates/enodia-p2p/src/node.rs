use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use async_trait::async_trait;
use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{Device, Envelope, api::Page, limits};
use enodia_sync::{IngestReport, Remote, SyncEngine, SyncReport};
use iroh::{
    Endpoint,
    endpoint::{Accept, ApplicationClose, Connection, ConnectionError, VarInt},
};
use tokio::sync::mpsc;
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use uuid::Uuid;

use crate::{
    Address, Relay,
    address::PLACES,
    endpoint::{bind, dial, places, port, unreachable},
    gate::Gate,
    wire::{self, ALPN, Answer, Request, call, protocol_error},
};

/// Strangers that may be shaking hands at the same time, in total and from
/// one address.
const HANDSHAKES: usize = 32;
const PER_SOURCE: usize = 4;
/// The QUIC handshake, which proves the device key.
const QUIC_HANDSHAKE: Duration = Duration::from_secs(5);
/// The first exchange of a member, once its key is known.
const HANDSHAKE: Duration = Duration::from_secs(10);
const NOT_A_MEMBER: u32 = 1;

/// Something a peer caused.
#[derive(Debug)]
pub enum NodeEvent {
    Connected(Uuid),
    Disconnected(Uuid),
    /// Where members of the group were last seen.
    Seen(Vec<(Uuid, Vec<SocketAddr>)>),
    Received(Uuid, IngestReport),
}

pub type Progress = mpsc::Receiver<NodeEvent>;

struct Shared {
    endpoint: Endpoint,
    engine: SyncEngine,
    connections: Mutex<HashMap<Uuid, Connection>>,
    seen: Mutex<BTreeMap<Uuid, Vec<SocketAddr>>>,
    events: mpsc::Sender<NodeEvent>,
    stop: CancellationToken,
    tasks: TaskTracker,
}

/// This device on the network. It serves members of the group and dials them.
#[derive(Clone)]
pub struct Node {
    shared: Arc<Shared>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn origin(device: Uuid) -> String {
    format!("peer:{device}")
}

fn refused() -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        "The other device does not accept this one. Sync the other devices first, or pair again if this one was revoked.",
    )
}

/// Why a connection ended, in terms of what the user can do.
fn ended(connection: &Connection, error: Error) -> Error {
    match connection.close_reason() {
        Some(ConnectionError::ApplicationClosed(ApplicationClose { error_code, .. }))
            if error_code == VarInt::from_u32(NOT_A_MEMBER) =>
        {
            refused()
        }
        _ => error,
    }
}

impl Node {
    /// Starts listening. Needs an unlocked vault, for the device key.
    pub async fn start(
        engine: SyncEngine,
        listen: u16,
        relay: Option<&Relay>,
    ) -> Result<(Self, Progress)> {
        let identity = engine.identity().await?;
        let key = identity.signing_key();
        let endpoint = bind(key.as_bytes(), listen, relay, ALPN).await?;
        let (events, progress) = mpsc::channel(64);
        let node = Self {
            shared: Arc::new(Shared {
                endpoint,
                engine,
                connections: Mutex::default(),
                seen: Mutex::default(),
                events,
                stop: CancellationToken::new(),
                tasks: TaskTracker::new(),
            }),
        };
        node.spawn(listen_for_peers(node.clone()));
        Ok((node, progress))
    }

    fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stop = self.shared.stop.clone();
        self.shared.tasks.spawn(async move {
            let _ = stop.run_until_cancelled_owned(work).await;
        });
    }

    /// Ends every connection and frees the port.
    pub async fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
        lock(&self.shared.connections).clear();
        self.shared.endpoint.close().await;
    }

    pub fn port(&self) -> u16 {
        port(&self.shared.endpoint)
    }

    pub fn places(&self) -> Vec<SocketAddr> {
        places(&self.shared.endpoint)
    }

    pub fn is_connected(&self, device: Uuid) -> bool {
        self.live(device).is_some()
    }

    fn live(&self, device: Uuid) -> Option<Connection> {
        lock(&self.shared.connections)
            .get(&device)
            .filter(|connection| connection.close_reason().is_none())
            .cloned()
    }

    /// What this device tells others, besides its own places.
    pub fn remember(&self, device: Uuid, places: Vec<SocketAddr>) {
        lock(&self.shared.seen).insert(device, places);
    }

    /// Drops a device that left the group.
    pub fn disconnect(&self, device: Uuid) {
        lock(&self.shared.seen).remove(&device);
        if let Some(connection) = lock(&self.shared.connections).remove(&device) {
            connection.close(NOT_A_MEMBER.into(), b"");
        }
    }

    /// Exchanges everything both devices miss, over the live connection or a
    /// new one.
    pub async fn sync(&self, device: &Device, address: &Address) -> Result<SyncReport> {
        let connection = match self.live(device.id) {
            Some(connection) => connection,
            None => self.connect(device, address).await?,
        };
        let peer = Peer(connection);
        enodia_sync::sync(&self.shared.engine, &origin(device.id), &peer)
            .await
            .map_err(|error| ended(&peer.0, error))
    }

    async fn connect(&self, device: &Device, address: &Address) -> Result<Connection> {
        let shared = &self.shared;
        let connection = tokio::select! {
            () = shared.stop.cancelled() => return Err(unreachable()),
            connection = dial(&shared.endpoint, &device.signing, address, ALPN) => connection?,
        };
        let answer = call(&connection, &Request::Hello(self.hello().await?)).await;
        let Answer::Hello(seen) = answer.map_err(|error| ended(&connection, error))? else {
            return Err(protocol_error());
        };
        self.adopt(device.id, connection.clone());
        self.learn(seen).await;
        Ok(connection)
    }

    async fn hello(&self) -> Result<Vec<(Uuid, Vec<SocketAddr>)>> {
        let own = self.shared.engine.identity().await?.id;
        let mut all = lock(&self.shared.seen).clone();
        all.insert(own, self.places());
        Ok(all
            .into_iter()
            .take(limits::DEVICES)
            .map(|(id, places)| (id, places.into_iter().take(PLACES).collect()))
            .collect())
    }

    async fn learn(&self, seen: Vec<(Uuid, Vec<SocketAddr>)>) {
        if seen.len() <= limits::DEVICES && seen.iter().all(|(_, p)| p.len() <= PLACES) {
            self.emit(NodeEvent::Seen(seen)).await;
        }
    }

    async fn emit(&self, event: NodeEvent) {
        // Nobody listening means the client is going away.
        let _ = self.shared.events.send(event).await;
    }

    /// Serves the peer until it leaves. Both sides can then ask.
    fn adopt(&self, device: Uuid, connection: Connection) {
        lock(&self.shared.connections).insert(device, connection.clone());
        let node = self.clone();
        self.spawn(async move {
            node.emit(NodeEvent::Connected(device)).await;
            node.serve(device, &connection).await;
            let current = node.release(device, &connection);
            if current {
                node.emit(NodeEvent::Disconnected(device)).await;
            }
        });
    }

    /// Forgets a connection that ended. Both devices may dial at once, and
    /// then the other connection stays.
    fn release(&self, device: Uuid, connection: &Connection) -> bool {
        let mut connections = lock(&self.shared.connections);
        let current = connections
            .get(&device)
            .is_some_and(|c| c.stable_id() == connection.stable_id());
        if current {
            connections.remove(&device);
        }
        current
    }

    /// The member this key belongs to, unless it was revoked.
    async fn member(&self, key: &[u8; 32]) -> Result<Option<Uuid>> {
        let Some(status) = self.shared.engine.status().await? else {
            return Ok(None);
        };
        Ok(status
            .members
            .iter()
            .find(|m| m.device.signing == *key && m.revoked.is_none())
            .map(|m| m.device.id)
            .filter(|id| *id != status.device_id && !status.revoked))
    }

    async fn welcome(&self, connection: Connection) -> Result<()> {
        let key = *connection.remote_id().as_bytes();
        let Some(device) = self.member(&key).await? else {
            tracing::debug!("refused a device that is not in the group");
            connection.close(NOT_A_MEMBER.into(), b"");
            return Ok(());
        };
        let first = async {
            let (mut send, mut receive) =
                connection.accept_bi().await.map_err(|_| unreachable())?;
            let Request::Hello(seen) = wire::read(&mut receive).await? else {
                return Err(protocol_error());
            };
            wire::write(&mut send, &Answer::Hello(self.hello().await?)).await?;
            Ok(seen)
        };
        let seen = tokio::time::timeout(HANDSHAKE, first)
            .await
            .map_err(|_| unreachable())??;
        self.adopt(device, connection);
        self.learn(seen).await;
        Ok(())
    }

    async fn serve(&self, device: Uuid, connection: &Connection) {
        // In order: a peer has no use for parallel requests, and this bounds
        // what it can make this device hold in memory.
        while let Ok((mut send, mut receive)) = connection.accept_bi().await {
            let Ok(request) = wire::read(&mut receive).await else {
                continue;
            };
            let key = connection.remote_id();
            if !matches!(self.member(key.as_bytes()).await, Ok(Some(_))) {
                connection.close(NOT_A_MEMBER.into(), b"");
                return;
            }
            let answer = self.answer(device, request).await.unwrap_or_else(|error| {
                tracing::debug!(code = ?error.code, "a request of a peer failed");
                Answer::Failed(error.code)
            });
            let _ = wire::write(&mut send, &answer).await;
        }
    }

    async fn answer(&self, device: Uuid, request: Request) -> Result<Answer> {
        match request {
            Request::Hello(_) => Ok(Answer::Hello(self.hello().await?)),
            Request::Pull(cursor) => Ok(Answer::Page(self.shared.engine.page(cursor).await?)),
            Request::Push(envelopes) => {
                if envelopes.len() > limits::BATCH {
                    return Err(Error::new(ErrorCode::LimitExceeded, "Too many changes."));
                }
                let engine = &self.shared.engine;
                let report = engine.ingest(&origin(device), envelopes, None).await?;
                self.emit(NodeEvent::Received(device, report)).await;
                Ok(Answer::Stored)
            }
        }
    }
}

async fn listen_for_peers(node: Node) {
    let gate = Gate::new(HANDSHAKES, PER_SOURCE);
    loop {
        let accept: Accept<'_> = node.shared.endpoint.accept();
        let Some(incoming) = accept.await else { return };
        let Some((incoming, pass)) = gate.admit(incoming) else {
            continue;
        };
        let peer = node.clone();
        node.spawn(async move {
            let _pass = pass;
            if let Ok(Ok(connection)) = tokio::time::timeout(QUIC_HANDSHAKE, incoming).await
                && let Err(error) = peer.welcome(connection).await
            {
                tracing::debug!(code = ?error.code, "a peer did not connect");
            }
        });
    }
}

struct Peer(Connection);

#[async_trait]
impl Remote for Peer {
    async fn pull(&self, cursor: u64) -> Result<Page> {
        match call(&self.0, &Request::Pull(cursor)).await? {
            Answer::Page(page) => Ok(page),
            _ => Err(protocol_error()),
        }
    }

    async fn push(&self, envelopes: Vec<Envelope>) -> Result<()> {
        match call(&self.0, &Request::Push(envelopes)).await? {
            Answer::Stored => Ok(()),
            _ => Err(protocol_error()),
        }
    }
}
