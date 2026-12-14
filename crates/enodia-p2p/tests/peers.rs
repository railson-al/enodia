//! Devices that sync directly, over real UDP sockets of this computer.
#![allow(clippy::unwrap_used)]

use std::{net::Ipv4Addr, time::Duration};

use enodia_core::{
    ErrorCode, Result,
    domain::RecordKind,
    ports::{Change, Record, RecordRepository},
};
use enodia_p2p::{Address, Node, NodeEvent, PairingHost, Progress, Relay, pairing_connect};
use enodia_protocol::Device;
use enodia_storage::Store;
use enodia_sync::{
    DeviceIdentity, SyncEngine, SyncedLibrary,
    pairing::{PairingCode, invite, join},
};
use enodia_vault::Vault;
use uuid::Uuid;
use zeroize::Zeroizing;

struct Peer {
    engine: SyncEngine,
    library: SyncedLibrary,
    _dir: tempfile::TempDir,
}

impl Peer {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let vault = Vault::default();
        vault.create(Some("correct horse"), None).unwrap();
        Self {
            engine: SyncEngine::new(store.clone(), vault.clone()),
            library: SyncedLibrary::new(store, vault),
            _dir: dir,
        }
    }

    async fn first() -> Self {
        let peer = Self::new().await;
        peer.engine.enable("First").await.unwrap();
        peer
    }

    /// Joins through a pairing at `host`, as two users would.
    async fn joined(to: &Self, relay: Option<Relay>) -> Self {
        let peer = Self::new().await;
        let code = PairingCode::generate().unwrap();
        let host = PairingHost::open(&code, 0, relay).await.unwrap();
        let typed: PairingCode = PairingCode::parse(&code.reveal()).unwrap();
        let address: Address = host.address().to_string().parse().unwrap();
        let identity = DeviceIdentity::generate("Joined").unwrap();
        let inviting = async {
            let channel = host.accept().await.unwrap();
            let end = channel.connection();
            let request = invite(&code, channel).await.unwrap();
            let short = request.short_code.clone();
            let device = request.device.clone();
            let welcome = to.engine.add_device(device, &request.name).await.unwrap();
            request.accept(&welcome).await.unwrap();
            end.delivered().await;
            host.close().await;
            short
        };
        let joining = async {
            let channel = pairing_connect(&typed, &address).await.unwrap();
            let joining = join(&typed, &identity, channel).await.unwrap();
            let short = joining.short_code.clone();
            (short, joining.finish().await.unwrap())
        };
        let (invited, (short, welcome)) = tokio::join!(inviting, joining);
        assert_eq!(invited, short);
        peer.engine.join(identity, welcome).await.unwrap();
        peer
    }

    async fn device(&self) -> Device {
        self.engine.identity().await.unwrap().device()
    }

    async fn node(&self) -> (Node, Progress) {
        Node::start(self.engine.clone(), 0, None).await.unwrap()
    }

    async fn put(&self, id: Uuid, text: &str) {
        let record = Record {
            kind: RecordKind::Snippet,
            id,
            payload: Zeroizing::new(text.as_bytes().to_vec()),
        };
        self.library
            .commit(vec![Change::Put(record)])
            .await
            .unwrap();
    }

    async fn text(&self, id: Uuid) -> Option<String> {
        let record = self.library.get(RecordKind::Snippet, id).await.unwrap()?;
        Some(String::from_utf8(record.payload.to_vec()).unwrap())
    }
}

fn address(node: &Node) -> Address {
    Address {
        places: node.places().iter().map(ToString::to_string).collect(),
        relay: None,
    }
}

async fn until(events: &mut Progress, wanted: impl Fn(&NodeEvent) -> bool) -> NodeEvent {
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let event = events.recv().await.unwrap();
            if wanted(&event) {
                return event;
            }
        }
    })
    .await
    .unwrap()
}

fn code<T>(result: Result<T>) -> ErrorCode {
    result.err().unwrap().code
}

#[tokio::test(flavor = "multi_thread")]
async fn paired_devices_exchange_changes_both_ways() {
    let a = Peer::first().await;
    let (early, late, shared) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    a.put(early, "before pairing").await;
    let b = Peer::joined(&a, None).await;
    let ((node_a, mut events_a), (node_b, mut events_b)) = (a.node().await, b.node().await);
    let (device_a, device_b) = (a.device().await, b.device().await);

    b.put(late, "from b").await;
    let report = node_b.sync(&device_a, &address(&node_a)).await.unwrap();
    assert_eq!((report.received.applied > 0, report.sent > 0), (true, true));
    assert_eq!(b.text(early).await.as_deref(), Some("before pairing"));
    assert_eq!(a.text(late).await.as_deref(), Some("from b"));
    until(
        &mut events_a,
        |e| matches!(e, NodeEvent::Connected(id) if *id == device_b.id),
    )
    .await;
    until(
        &mut events_a,
        |e| matches!(e, NodeEvent::Received(_, r) if r.applied > 0),
    )
    .await;
    // Each one learns where the other is.
    let NodeEvent::Seen(seen) = until(&mut events_b, |e| matches!(e, NodeEvent::Seen(_))).await
    else {
        unreachable!()
    };
    assert_eq!(seen, [(device_a.id, node_a.places())]);

    // The other direction needs no address: the connection is already there.
    a.put(shared, "edited in a").await;
    node_a.sync(&device_b, &Address::default()).await.unwrap();
    assert_eq!(b.text(shared).await.as_deref(), Some("edited in a"));

    // Repeating changes nothing, deletes travel and concurrent edits conflict.
    let again = node_b.sync(&device_a, &Address::default()).await.unwrap();
    assert_eq!((again.received.applied, again.sent), (0, 0));
    b.library
        .commit(vec![Change::Delete {
            kind: RecordKind::Snippet,
            id: late,
        }])
        .await
        .unwrap();
    a.put(shared, "a").await;
    b.put(shared, "b").await;
    let report = node_b.sync(&device_a, &Address::default()).await.unwrap();
    assert_eq!(report.received.conflicts, 1);
    assert_eq!(a.text(late).await, None);
    assert_eq!(a.engine.conflicts().await.unwrap().len(), 1);

    node_a.stop().await;
    until(&mut events_b, |e| matches!(e, NodeEvent::Disconnected(_))).await;
    assert!(!node_b.is_connected(device_a.id));
    node_b.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_wait_for_an_absent_peer_and_pass_through_a_third() {
    let a = Peer::first().await;
    let b = Peer::joined(&a, None).await;
    let c = Peer::joined(&a, None).await;
    let (device_a, device_b) = (a.device().await, b.device().await);
    let (node_b, _events_b) = b.node().await;
    let id = Uuid::new_v4();

    // Nobody listens there. The edit is safe and the failure is clear.
    b.put(id, "offline").await;
    let gone: Address = "127.0.0.1:9".parse().unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        code(node_b.sync(&device_a, &gone).await),
        ErrorCode::Unreachable
    );
    assert!(started.elapsed() < Duration::from_secs(12));
    assert_eq!(
        code(node_b.sync(&device_a, &Address::default()).await),
        ErrorCode::Unreachable
    );

    let (node_a, _events_a) = a.node().await;
    node_b.sync(&device_a, &address(&node_a)).await.unwrap();
    // B never heard of C before this sync, and then C gets B's change from A.
    let (node_c, _events_c) = c.node().await;
    node_c.sync(&device_a, &address(&node_a)).await.unwrap();
    assert_eq!(c.text(id).await.as_deref(), Some("offline"));
    node_c.sync(&device_b, &address(&node_b)).await.unwrap();
    for node in [node_a, node_b, node_c] {
        node.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_and_revoked_devices_are_refused() {
    let a = Peer::first().await;
    let b = Peer::joined(&a, None).await;
    let (device_a, device_b) = (a.device().await, b.device().await);
    let ((node_a, mut events_a), (node_b, _events_b)) = (a.node().await, b.node().await);
    let home = address(&node_a);

    let stranger = Peer::first().await;
    let (node_s, _events_s) = stranger.node().await;
    assert_eq!(
        code(node_s.sync(&device_a, &home).await),
        ErrorCode::PermissionDenied
    );
    // Nobody can take the place of a device: its key is its address.
    let posing = Device {
        signing: stranger.device().await.signing,
        ..device_a.clone()
    };
    assert_eq!(
        code(node_b.sync(&posing, &home).await),
        ErrorCode::Unreachable
    );

    node_b.sync(&device_a, &home).await.unwrap();
    until(&mut events_a, |e| matches!(e, NodeEvent::Connected(_))).await;
    a.engine.revoke(device_b.id).await.unwrap();
    let secret = Uuid::new_v4();
    a.put(secret, "after revocation").await;
    b.put(Uuid::new_v4(), "from a revoked device").await;
    // Also over the connection that was open before.
    let refused = node_b.sync(&device_a, &home).await;
    assert_eq!(code(refused), ErrorCode::PermissionDenied);
    assert_eq!(
        code(node_b.sync(&device_a, &home).await),
        ErrorCode::PermissionDenied
    );
    assert_eq!(b.text(secret).await, None);
    assert_eq!(a.library.list(RecordKind::Snippet).await.unwrap().len(), 1);
    for node in [node_a, node_b, node_s] {
        node.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_code_reaches_nobody() {
    let code = PairingCode::generate().unwrap();
    let host = PairingHost::open(&code, 0, None).await.unwrap();
    let other = PairingCode::generate().unwrap();
    let error = pairing_connect(&other, &host.address())
        .await
        .err()
        .unwrap();
    assert_eq!(error.code, ErrorCode::Unreachable);
    host.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_of_the_user_connects_devices_without_a_route() {
    let mut config = iroh_relay::server::ServerConfig::default();
    config.relay = Some(iroh_relay::server::RelayConfig::new((
        Ipv4Addr::LOCALHOST,
        0,
    )));
    let server = iroh_relay::server::Server::spawn(config).await.unwrap();
    let url = format!("http://{}", server.http_addr().unwrap());
    let relay: Relay = url.parse().unwrap();

    let a = Peer::first().await;
    let b = Peer::joined(&a, Some(relay.clone())).await;
    let id = Uuid::new_v4();
    a.put(id, "through the relay").await;
    let start = |peer: &Peer| {
        let (engine, relay) = (peer.engine.clone(), relay.clone());
        async move { Node::start(engine, 0, Some(&relay)).await.unwrap() }
    };
    let ((node_a, _events_a), (node_b, _events_b)) = (start(&a).await, start(&b).await);
    let only_relay = Address {
        places: Vec::new(),
        relay: Some(relay),
    };
    let device = a.device().await;
    // The relay may still be connecting to the other device.
    for attempt in 0.. {
        match node_b.sync(&device, &only_relay).await {
            Ok(_) => break,
            Err(error) => assert!(attempt < 5, "{error}"),
        }
    }
    assert_eq!(b.text(id).await.as_deref(), Some("through the relay"));
    node_a.stop().await;
    node_b.stop().await;
}
