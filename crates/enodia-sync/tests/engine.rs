//! Devices that only meet through an untrusted log.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeMap, sync::Mutex};

use async_trait::async_trait;
use enodia_core::{
    Error, ErrorCode, Result,
    domain::RecordKind,
    ports::{Change, Record},
};
use enodia_protocol::{Envelope, api::Page, to_bytes};
use enodia_storage::Store;
use enodia_sync::{
    DeviceIdentity, IngestReport, Remote, SyncEngine, SyncReport, SyncedLibrary,
    pairing::{Channel, PairingCode, invite, join},
    sync,
};
use enodia_vault::Vault;
use tokio::sync::mpsc;
use uuid::Uuid;
use zeroize::Zeroizing;

struct Server {
    id: Mutex<Uuid>,
    log: Mutex<Vec<Envelope>>,
}

impl Server {
    fn new() -> Self {
        Self {
            id: Mutex::new(Uuid::new_v4()),
            log: Mutex::default(),
        }
    }
}

#[async_trait]
impl Remote for Server {
    async fn pull(&self, cursor: u64) -> Result<Page> {
        let log = self.log.lock().unwrap();
        let start = usize::try_from(cursor).unwrap().min(log.len());
        let envelopes: Vec<_> = log[start..].iter().take(7).cloned().collect();
        Ok(Page {
            log_id: *self.id.lock().unwrap(),
            next: (start + envelopes.len()) as u64,
            head: log.len() as u64,
            envelopes,
        })
    }

    async fn push(&self, envelopes: Vec<Envelope>) -> Result<()> {
        let mut log = self.log.lock().unwrap();
        for envelope in envelopes {
            if !log.iter().any(|e| e.header.op_id == envelope.header.op_id) {
                log.push(envelope);
            }
        }
        Ok(())
    }
}

struct Peer {
    engine: SyncEngine,
    library: SyncedLibrary,
    store: Store,
    _dir: tempfile::TempDir,
}

use enodia_core::ports::RecordRepository;

impl Peer {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let vault = Vault::default();
        vault.create(Some("correct horse"), None).unwrap();
        Self {
            engine: SyncEngine::new(store.clone(), vault.clone()),
            library: SyncedLibrary::new(store.clone(), vault),
            store,
            _dir: dir,
        }
    }

    async fn first() -> Self {
        let peer = Self::new().await;
        peer.engine.enable("First").await.unwrap();
        peer
    }

    async fn added_by(inviter: &Self, name: &str) -> Self {
        let peer = Self::new().await;
        peer.enter(inviter, name).await;
        peer
    }

    async fn enter(&self, inviter: &Self, name: &str) {
        let identity = DeviceIdentity::generate(name).unwrap();
        let welcome = inviter
            .engine
            .add_device(identity.device(), name)
            .await
            .unwrap();
        self.engine.join(identity, welcome).await.unwrap();
    }

    async fn id(&self) -> Uuid {
        self.engine.status().await.unwrap().unwrap().device_id
    }

    async fn put(&self, id: Uuid, text: &str) {
        self.library
            .commit(vec![Change::Put(Record {
                kind: RecordKind::Snippet,
                id,
                payload: Zeroizing::new(text.as_bytes().to_vec()),
            })])
            .await
            .unwrap();
    }

    async fn delete(&self, id: Uuid) {
        self.library
            .commit(vec![Change::Delete {
                kind: RecordKind::Snippet,
                id,
            }])
            .await
            .unwrap();
    }

    async fn get(&self, id: Uuid) -> Option<String> {
        let record = self.library.get(RecordKind::Snippet, id).await.unwrap();
        record.map(|r| String::from_utf8(r.payload.to_vec()).unwrap())
    }

    async fn all(&self) -> BTreeMap<Uuid, Vec<u8>> {
        let records = self.library.list(RecordKind::Snippet).await.unwrap();
        records
            .into_iter()
            .map(|r| (r.id, r.payload.to_vec()))
            .collect()
    }

    async fn sync(&self, server: &Server) -> SyncReport {
        sync(&self.engine, "server", server).await.unwrap()
    }

    async fn sent(&self) -> Vec<Envelope> {
        self.engine.outgoing(0, None).await.unwrap().0
    }

    async fn receive(&self, envelopes: Vec<Envelope>) -> IngestReport {
        self.engine.ingest("test", envelopes, None).await.unwrap()
    }
}

async fn settle(peers: &[&Peer], server: &Server) {
    for _ in 0..3 {
        for peer in peers {
            peer.sync(server).await;
        }
    }
}

#[tokio::test]
async fn offline_edits_converge_and_leak_nothing() {
    let server = Server::new();
    let a = Peer::new().await;
    let (x, y, z) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    a.put(x, "before-sync-marker").await;
    a.engine.enable("Laptop-marker").await.unwrap();
    let b = Peer::added_by(&a, "Desktop-marker").await;
    settle(&[&a, &b], &server).await;
    assert_eq!(b.get(x).await.unwrap(), "before-sync-marker");

    a.put(y, "a-marker").await;
    b.put(z, "b-marker").await;
    b.delete(x).await;
    settle(&[&a, &b], &server).await;
    assert_eq!(a.all().await, b.all().await);
    assert_eq!(a.all().await.len(), 2);
    assert!(a.engine.conflicts().await.unwrap().is_empty());

    // Nothing new: nothing moves.
    let again = a.sync(&server).await;
    assert_eq!((again.sent, again.received.applied), (0, 0));

    for envelope in server.log.lock().unwrap().iter() {
        let bytes = to_bytes(envelope).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"marker"));
        for id in [x, y, z] {
            assert!(!bytes.windows(16).any(|w| w == id.as_bytes()));
        }
    }
}

#[tokio::test]
async fn concurrent_edits_are_kept_until_the_user_decides() {
    let server = Server::new();
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let c = Peer::added_by(&b, "C").await;
    let id = Uuid::new_v4();
    a.put(id, "base").await;
    settle(&[&a, &b, &c], &server).await;

    a.put(id, "from a").await;
    b.put(id, "from b").await;
    settle(&[&a, &b, &c], &server).await;
    assert_eq!(a.get(id).await.unwrap(), "from a");
    assert_eq!(b.get(id).await.unwrap(), "from b");
    for peer in [&a, &b, &c] {
        let conflicts = peer.engine.conflicts().await.unwrap();
        assert_eq!((conflicts.len(), conflicts[0].others.len()), (1, 1));
    }

    // An edit that ignores the conflict does not discard the other side.
    a.put(id, "from a, again").await;
    settle(&[&a, &b, &c], &server).await;
    let conflict = b.engine.conflicts().await.unwrap().remove(0);
    let other = &conflict.others[0];
    assert_eq!(other.payload.as_ref().unwrap().as_slice(), b"from a, again");

    // A stale screen cannot discard a version it did not show.
    let stale = b
        .engine
        .resolve(id, None, &[Uuid::new_v4()])
        .await
        .unwrap_err();
    assert_eq!(stale.code, ErrorCode::Conflict);
    b.engine
        .resolve(id, Some(other.op_id), &[other.op_id])
        .await
        .unwrap();
    settle(&[&a, &b, &c], &server).await;
    for peer in [&a, &b, &c] {
        assert_eq!(peer.get(id).await.unwrap(), "from a, again");
        assert!(peer.engine.conflicts().await.unwrap().is_empty());
    }
}

#[tokio::test]
async fn equal_edits_merge_and_deletes_do_not_resurrect() {
    let server = Server::new();
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let (same, gone) = (Uuid::new_v4(), Uuid::new_v4());
    a.put(same, "equal").await;
    b.put(same, "equal").await;
    a.put(gone, "old").await;
    settle(&[&a, &b], &server).await;
    assert!(a.engine.conflicts().await.unwrap().is_empty());

    let old: Vec<_> = server.log.lock().unwrap().clone();
    a.delete(gone).await;
    settle(&[&a, &b], &server).await;
    let report = b.receive(old).await;
    assert_eq!((report.applied, report.conflicts), (0, 0));
    assert_eq!(b.get(gone).await, None);

    // Deleted here, edited there: both outcomes are offered.
    a.delete(same).await;
    b.put(same, "still useful").await;
    settle(&[&a, &b], &server).await;
    assert_eq!(a.engine.conflicts().await.unwrap().len(), 1);
    assert!(
        b.engine.conflicts().await.unwrap()[0].others[0]
            .payload
            .is_none()
    );
}

#[tokio::test]
async fn altered_replayed_and_foreign_changes_are_refused() {
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let id = Uuid::new_v4();
    a.put(id, "good").await;
    let good = a.sent().await;

    type Mutation = fn(&mut Envelope);
    let mutations: [Mutation; 6] = [
        |e| *e.sealed.last_mut().unwrap() ^= 1,
        |e| e.sealed.truncate(10),
        |e| e.signature[3] ^= 1,
        |e| e.header.entity_id = Uuid::new_v4(),
        |e| e.header.epoch.number += 1,
        |e| e.header.sequence += 1,
    ];
    for mutate in mutations {
        let mut bad = good.clone();
        bad.iter_mut().for_each(mutate);
        let count = bad.len();
        assert_eq!(b.receive(bad).await.rejected, count);
        assert!(b.all().await.is_empty());
    }

    // Same bytes twice, in one batch and across batches.
    let twice = [good.clone(), good.clone()].concat();
    let report = b.receive(twice).await;
    assert_eq!((report.rejected, report.quarantined), (0, 0));
    assert_eq!(b.get(id).await.unwrap(), "good");
    assert_eq!(b.receive(good).await.applied, 0);

    // Another group: the signer is unknown, so nothing is applied.
    let stranger = Peer::first().await;
    stranger.put(id, "evil").await;
    let report = b.receive(stranger.sent().await).await;
    assert_eq!((report.applied, report.quarantined), (0, 1));
    assert_eq!(b.get(id).await.unwrap(), "good");
}

#[tokio::test]
async fn revoked_devices_lose_future_access() {
    let server = Server::new();
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let lost = Peer::added_by(&a, "Lost").await;
    let (old, new, after) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    lost.put(old, "written before").await;
    settle(&[&a, &b, &lost], &server).await;

    a.engine.revoke(lost.id().await).await.unwrap();
    a.put(new, "secret after revocation").await;
    a.sync(&server).await;
    b.sync(&server).await;
    assert_eq!(b.get(new).await.unwrap(), "secret after revocation");
    assert_eq!(b.get(old).await.unwrap(), "written before");

    // It still fetches the log, but cannot read or contribute.
    lost.put(after, "intruder").await;
    lost.sync(&server).await;
    assert_eq!(lost.get(new).await, None);
    let status = lost.engine.status().await.unwrap().unwrap();
    assert!(status.revoked);
    let refused = sync(&lost.engine, "server", &server).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::PermissionDenied);
    server.push(lost.sent().await).await.unwrap();
    assert!(b.sync(&server).await.received.rejected > 0);
    assert_eq!(b.get(after).await, None);

    // Local work goes on, and the device can come back as a new one.
    lost.engine.disable().await.unwrap();
    lost.enter(&a, "Found").await;
    settle(&[&a, &b, &lost], &server).await;
    assert_eq!(lost.get(new).await.unwrap(), "secret after revocation");
    assert_eq!(a.get(after).await.unwrap(), "intruder");
    assert_eq!(a.all().await, lost.all().await);
    assert_eq!(a.all().await, b.all().await);
}

#[tokio::test]
async fn membership_changes_made_offline_combine() {
    let server = Server::new();
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let lost = Peer::added_by(&a, "Lost").await;
    settle(&[&a, &b, &lost], &server).await;

    // A rotates the key while B adds a device that A does not know, and B
    // accepts a change from the device A is revoking.
    let late = Uuid::new_v4();
    lost.put(late, "late").await;
    lost.sync(&server).await;
    b.sync(&server).await;
    a.engine.revoke(lost.id().await).await.unwrap();
    let c = Peer::added_by(&b, "C").await;
    let (from_a, from_c) = (Uuid::new_v4(), Uuid::new_v4());
    a.put(from_a, "a").await;
    c.put(from_c, "c").await;
    settle(&[&a, &b, &c], &server).await;
    settle(&[&c, &b, &a], &server).await;
    assert_eq!(a.all().await.len(), 3);
    assert_eq!(a.all().await, b.all().await);
    assert_eq!(a.all().await, c.all().await);

    // Two devices revoke different ones at the same time. The final key must
    // be unknown to both of the removed devices.
    let d = Peer::added_by(&a, "D").await;
    settle(&[&a, &b, &c, &d], &server).await;
    a.engine.revoke(c.id().await).await.unwrap();
    b.engine.revoke(d.id().await).await.unwrap();
    settle(&[&a, &b], &server).await;
    let last = Uuid::new_v4();
    a.put(last, "final").await;
    settle(&[&a, &b], &server).await;
    assert_eq!(b.get(last).await.unwrap(), "final");
    for removed in [&c, &d] {
        let _ = sync(&removed.engine, "server", &server).await;
        assert_eq!(removed.get(last).await, None);
    }
}

#[tokio::test]
async fn a_replaced_or_rewound_server_loses_nothing() {
    let server = Server::new();
    let a = Peer::first().await;
    let b = Peer::added_by(&a, "B").await;
    let (x, y) = (Uuid::new_v4(), Uuid::new_v4());
    a.put(x, "x").await;
    settle(&[&a, &b], &server).await;
    let backup = server.log.lock().unwrap().clone();
    b.put(y, "y").await;
    settle(&[&a, &b], &server).await;

    *server.log.lock().unwrap() = backup;
    let report = a.sync(&server).await;
    assert!(report.rewound);
    let c = Peer::added_by(&a, "C").await;
    c.sync(&server).await;
    assert_eq!(c.get(y).await.unwrap(), "y");

    server.log.lock().unwrap().clear();
    *server.id.lock().unwrap() = Uuid::new_v4();
    assert!(b.sync(&server).await.rewound);
    let d = Peer::added_by(&a, "D").await;
    settle(&[&a, &b, &d], &server).await;
    assert_eq!(d.all().await, a.all().await);
}

/// Deterministic random walk over edits, deletes and partial syncs.
#[tokio::test]
async fn random_histories_converge() {
    for seed in 1..=6_u64 {
        let server = Server::new();
        let a = Peer::first().await;
        let b = Peer::added_by(&a, "B").await;
        let c = Peer::added_by(&a, "C").await;
        let peers = [&a, &b, &c];
        let ids: Vec<_> = (0..4).map(|_| Uuid::new_v4()).collect();
        let mut state = seed;
        let mut next = |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            usize::try_from(state % bound as u64).unwrap()
        };
        for step in 0..60 {
            let peer = peers[next(3)];
            let id = ids[next(4)];
            match next(5) {
                0 => peer.delete(id).await,
                1 | 2 => peer.put(id, &format!("{}", step % 7)).await,
                _ => {
                    peer.sync(&server).await;
                }
            }
        }
        settle(&peers, &server).await;
        for _ in 0..4 {
            for peer in peers {
                for conflict in peer.engine.conflicts().await.unwrap() {
                    let seen: Vec<_> = conflict.others.iter().map(|o| o.op_id).collect();
                    peer.engine.resolve(conflict.id, None, &seen).await.unwrap();
                }
                settle(&peers, &server).await;
            }
        }
        assert_eq!(a.all().await, b.all().await, "seed {seed}");
        assert_eq!(a.all().await, c.all().await, "seed {seed}");
        for peer in peers {
            assert!(peer.engine.conflicts().await.unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn a_failed_commit_leaves_no_trace() {
    let a = Peer::first().await;
    let (small, large) = (Uuid::new_v4(), Uuid::new_v4());
    let put = |id, size| {
        Change::Put(Record {
            kind: RecordKind::Snippet,
            id,
            payload: Zeroizing::new(vec![b'x'; size]),
        })
    };
    let result = a
        .library
        .commit(vec![put(small, 10), put(large, 600 * 1024)])
        .await;
    assert_eq!(result.unwrap_err().code, ErrorCode::LimitExceeded);
    assert_eq!(a.get(small).await, None);
    assert!(a.sent().await.is_empty());
    assert_eq!(a.store.remote("server").await.unwrap().push, 0);
}

struct Pipe(mpsc::Sender<Vec<u8>>, mpsc::Receiver<Vec<u8>>);

#[async_trait]
impl Channel for Pipe {
    async fn send(&mut self, message: Vec<u8>) -> Result<()> {
        self.0.send(message).await.map_err(|_| Error::cancelled())
    }

    async fn receive(&mut self) -> Result<Vec<u8>> {
        self.1.recv().await.ok_or_else(Error::cancelled)
    }
}

fn pipes() -> (Pipe, Pipe) {
    let (a, b) = (mpsc::channel(8), mpsc::channel(8));
    (Pipe(a.0, b.1), Pipe(b.0, a.1))
}

#[tokio::test]
async fn pairing_needs_the_code_and_the_approval() {
    let a = Peer::first().await;
    let code = PairingCode::generate().unwrap();
    let typed = PairingCode::parse(&code.reveal().to_lowercase().replace('-', " ")).unwrap();
    assert_eq!(typed.mailbox().unwrap(), code.mailbox().unwrap());
    assert!(PairingCode::parse("").is_err());
    assert!(PairingCode::parse(&code.reveal()[1..]).is_err());
    assert!(PairingCode::parse(&"Z".repeat(26)).is_err());

    let identity = DeviceIdentity::generate("New").unwrap();
    let (left, right) = pipes();
    let (request, joining) = tokio::join!(invite(&code, left), join(&typed, &identity, right));
    let (request, joining) = (request.unwrap(), joining.unwrap());
    assert_eq!(request.short_code, joining.short_code);
    assert_eq!(request.name, "New");
    let welcome = a
        .engine
        .add_device(request.device.clone(), &request.name)
        .await
        .unwrap();
    let (sent, received) = tokio::join!(request.accept(&welcome), joining.finish());
    sent.unwrap();
    let b = Peer::new().await;
    b.engine.join(identity, received.unwrap()).await.unwrap();
    assert_eq!(b.engine.status().await.unwrap().unwrap().members.len(), 2);

    // Refused.
    let identity = DeviceIdentity::generate("New").unwrap();
    let (left, right) = pipes();
    let (request, joining) = tokio::join!(invite(&code, left), join(&code, &identity, right));
    let (sent, received) = tokio::join!(request.unwrap().refuse(), joining.unwrap().finish());
    sent.unwrap();
    assert_eq!(received.err().unwrap().code, ErrorCode::PermissionDenied);

    // Wrong code.
    let (left, right) = pipes();
    let wrong = PairingCode::generate().unwrap();
    let (request, joining) = tokio::join!(invite(&code, left), join(&wrong, &identity, right));
    assert_eq!(request.err().unwrap().code, ErrorCode::AuthenticationFailed);
    assert!(joining.is_err());
}
