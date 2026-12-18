//! Attacks by a member that signs envelopes the honest code never writes.
#![allow(clippy::unwrap_used)]

use enodia_core::ports::Record;
use enodia_storage::Store;

use super::*;

struct Peer {
    engine: SyncEngine,
    _dir: tempfile::TempDir,
}

impl Peer {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).await.unwrap();
        let vault = Vault::default();
        vault.create(Some("correct horse"), None).unwrap();
        Self {
            engine: SyncEngine::new(store, vault),
            _dir: dir,
        }
    }

    async fn first() -> Self {
        let peer = Self::new().await;
        peer.engine.enable("First").await.unwrap();
        peer
    }

    async fn added_by(inviter: &Self) -> Self {
        let peer = Self::new().await;
        let identity = DeviceIdentity::generate("Other").unwrap();
        let welcome = inviter
            .engine
            .add_device(identity.device(), "Other")
            .await
            .unwrap();
        peer.engine.join(identity, welcome).await.unwrap();
        peer
    }

    async fn state(&self) -> State {
        let mut tx = self.engine.store.sync_tx().await.unwrap();
        self.engine.require(&mut tx).await.unwrap()
    }

    async fn id(&self) -> Uuid {
        self.state().await.identity.id
    }

    async fn sent(&self) -> Vec<Envelope> {
        self.engine.outgoing(0, None).await.unwrap().0
    }

    async fn receive(&self, envelopes: Vec<Envelope>) -> IngestReport {
        self.engine.ingest("test", envelopes, None).await.unwrap()
    }

    async fn hear(&self, others: &[&Self]) {
        for other in others {
            self.receive(other.sent().await).await;
        }
    }

    async fn put(&self, id: Uuid, text: &str) {
        self.engine
            .commit(vec![Change::Put(Record {
                kind: RecordKind::Snippet,
                id,
                payload: Zeroizing::new(text.as_bytes().to_vec()),
            })])
            .await
            .unwrap();
    }

    async fn get(&self, id: Uuid) -> Option<Vec<u8>> {
        let mut tx = self.engine.store.sync_tx().await.unwrap();
        let record = tx.record(id).await.unwrap()?;
        self.engine
            .open_record(id, &record)
            .unwrap()
            .map(|p| p.to_vec())
    }

    async fn bound(&self, device: Uuid) -> Option<u64> {
        self.state().await.member(device).unwrap().revoked
    }

    /// Signs any content with any sequence and history, as a hostile build
    /// of this device could.
    async fn forge(&self, content: Content, sequence: u64, mut version: VersionVector) -> Envelope {
        let state = self.state().await;
        let me = state.identity.id;
        version.set(me, sequence);
        let (entity_id, epoch) = match &content {
            Content::Record { id, .. } => {
                (state.wire_id(*id).unwrap(), state.current().unwrap().epoch)
            }
            _ => (Uuid::new_v4(), state.genesis().unwrap().epoch),
        };
        let header = Header {
            op_id: Uuid::new_v4(),
            entity_id,
            control: content.is_control(),
            device_id: me,
            sequence,
            version,
            epoch,
            schema: SCHEMA,
        };
        let plain = to_bytes(&content).unwrap();
        let sealed = seal(&state.key(epoch).unwrap(), &header.aad().unwrap(), &plain).unwrap();
        Envelope::sign(header, sealed, &state.identity.signing_key()).unwrap()
    }

    async fn forge_record(&self, id: Uuid, sequence: u64, version: VersionVector) -> Envelope {
        let content = Content::Record {
            kind: RecordKind::Snippet.as_str().to_owned(),
            id,
            payload: Some(Zeroizing::new(b"forged".to_vec())),
        };
        self.forge(content, sequence, version).await
    }

    async fn next_sequence(&self) -> u64 {
        self.state().await.sequence + 1
    }

    async fn sealed_to(&self, others: &[&Self], epoch: Epoch, key: &[u8; 32]) -> SealedKeys {
        let mut keys = Vec::new();
        for other in others {
            let device = other.state().await.identity.device();
            keys.push((device.id, seal_key(&device, epoch, key).unwrap()));
        }
        keys
    }
}

async fn group(count: usize) -> Vec<Peer> {
    let mut peers = vec![Peer::first().await];
    for _ in 1..count {
        let peer = Peer::added_by(&peers[0]).await;
        peers.push(peer);
    }
    let refs: Vec<&Peer> = peers.iter().collect();
    for peer in &refs {
        peer.hear(&refs).await;
    }
    peers
}

fn epoch(number: u64) -> Epoch {
    Epoch {
        number,
        id: Uuid::max(),
    }
}

#[tokio::test]
async fn a_planted_epoch_number_cannot_block_revocation() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    let planted = epoch(u64::MAX);
    let keys = x.sealed_to(&[a], planted, &[7; 32]).await;
    let grant = x
        .forge(
            Content::Grant {
                epoch: planted,
                keys,
            },
            x.next_sequence().await,
            VersionVector::default(),
        )
        .await;
    let report = a.receive(vec![grant]).await;
    assert_eq!((report.applied, report.quarantined), (0, 1));
    assert_eq!(a.state().await.current().unwrap().epoch.number, 1);

    a.engine.revoke(x.id().await).await.unwrap();
    assert_eq!(a.state().await.current().unwrap().epoch.number, 2);
}

#[tokio::test]
async fn a_key_planted_by_a_revoked_device_is_replaced() {
    let peers = group(3).await;
    let (a, x, c) = (&peers[0], &peers[1], &peers[2]);
    // X hands C a key it chose, without listing itself.
    let planted = epoch(2);
    let keys = x.sealed_to(&[c], planted, &[7; 32]).await;
    let grant = x
        .forge(
            Content::Grant {
                epoch: planted,
                keys,
            },
            x.next_sequence().await,
            VersionVector::default(),
        )
        .await;
    assert_eq!(c.receive(vec![grant]).await.applied, 1);
    assert_eq!(c.state().await.current().unwrap().epoch, planted);

    a.engine.revoke(x.id().await).await.unwrap();
    c.hear(&[a]).await;
    let state = c.state().await;
    assert!(state.member(x.id().await).unwrap().revoked.is_some());
    let current = state.current().unwrap().epoch;
    assert_ne!(current, planted);
    assert_eq!(current.number, 3);
}

#[tokio::test]
async fn a_revoked_device_cannot_reuse_a_compacted_sequence() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    let id = Uuid::new_v4();
    let first = x.next_sequence().await;
    x.put(id, "one").await;
    x.put(id, "two").await;
    a.hear(&[x]).await;
    // The first edit was replaced, so no log keeps its sequence.
    let x_id = x.id().await;
    let kept = x.sent().await;
    assert!(
        !kept
            .iter()
            .any(|e| e.header.device_id == x_id && e.header.sequence == first)
    );

    a.engine.revoke(x_id).await.unwrap();
    let forged = x
        .forge_record(Uuid::new_v4(), first, VersionVector::default())
        .await;
    let report = a.receive(vec![forged]).await;
    assert_eq!((report.applied, report.rejected), (0, 1));
}

#[tokio::test]
async fn mutual_revocation_revokes_both_in_any_order() {
    let peers = group(4).await;
    let (a, x, b, c) = (&peers[0], &peers[1], &peers[2], &peers[3]);
    let (a_id, x_id) = (a.id().await, x.id().await);
    // Neither has heard of the other's revocation.
    x.engine.revoke(a_id).await.unwrap();
    a.engine.revoke(x_id).await.unwrap();
    let (from_a, from_x) = (a.sent().await, x.sent().await);

    b.receive(from_x.clone()).await;
    b.receive(from_a.clone()).await;
    c.receive(from_a).await;
    c.receive(from_x).await;
    for peer in [b, c] {
        assert!(peer.bound(a_id).await.is_some());
        assert!(peer.bound(x_id).await.is_some());
        let state = peer.state().await;
        let current = state.current().unwrap().epoch;
        assert!(!state.grants.contains(&(current, a_id)));
        assert!(!state.grants.contains(&(current, x_id)));
    }
    // Each one learns that it was revoked as well.
    for peer in [a, x] {
        let others: Vec<Envelope> = [b.sent().await, c.sent().await].concat();
        let _ = peer.engine.ingest("test", others, None).await;
        assert!(peer.engine.status().await.unwrap().unwrap().revoked);
    }
}

#[tokio::test]
async fn a_revocation_after_being_revoked_is_refused() {
    let peers = group(3).await;
    let (a, x, b) = (&peers[0], &peers[1], &peers[2]);
    a.engine.revoke(x.id().await).await.unwrap();
    x.hear(&[a]).await;
    // X knows it was revoked, so its revocation of A is not concurrent.
    let content = Content::Revoke {
        device: a.id().await,
        last_sequence: a.state().await.sequence,
        epoch: epoch(2),
        keys: Vec::new(),
    };
    let late = x
        .forge(content, x.next_sequence().await, VersionVector::default())
        .await;
    b.hear(&[a]).await;
    assert_eq!(b.receive(vec![late]).await.rejected, 1);
    assert!(b.bound(a.id().await).await.is_none());
}

#[tokio::test]
async fn others_cannot_claim_changes_of_this_device() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    let id = Uuid::new_v4();
    let mut version = VersionVector::default();
    version.set(a.id().await, 1_000_000);
    let forged = x.forge_record(id, x.next_sequence().await, version).await;
    let report = a.receive(vec![forged]).await;
    assert_eq!((report.applied, report.quarantined), (0, 1));
    assert_eq!(a.get(id).await, None);
}

#[tokio::test]
async fn a_new_change_never_lowers_its_own_history() {
    let a = Peer::first().await;
    let id = Uuid::new_v4();
    a.put(id, "one").await;
    // A history above this device's counter, as a restore could leave.
    let me = a.id().await;
    let mut tx = a.engine.store.sync_tx().await.unwrap();
    let mut record = tx.record(id).await.unwrap().unwrap();
    let mut history: VersionVector = from_bytes(record.version.as_deref().unwrap()).unwrap();
    history.set(me, 50);
    record.version = Some(to_bytes(&history).unwrap());
    tx.put_record(id, &record).await.unwrap();
    tx.commit().await.unwrap();

    a.put(id, "two").await;
    let latest = a.sent().await.pop().unwrap();
    assert_eq!(latest.header.version.get(me), 51);
    assert!(latest.header.version.covers(&history));
}

#[tokio::test]
async fn a_device_cannot_revoke_itself() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    let x_id = x.id().await;
    let content = Content::Revoke {
        device: x_id,
        last_sequence: u64::MAX - 1,
        epoch: epoch(2),
        keys: Vec::new(),
    };
    let forged = x
        .forge(content, x.next_sequence().await, VersionVector::default())
        .await;
    assert_eq!(a.receive(vec![forged]).await.rejected, 1);
    assert_eq!(a.bound(x_id).await, None);
}

#[tokio::test]
async fn revoking_again_lowers_a_bound_set_too_high() {
    let peers = group(3).await;
    let (a, x, b) = (&peers[0], &peers[1], &peers[2]);
    let x_id = x.id().await;
    // B, colluding with X, revokes it with a bound that covers everything.
    let new = epoch(2);
    let keys = b.sealed_to(&[a], new, &[9; 32]).await;
    let content = Content::Revoke {
        device: x_id,
        last_sequence: 1_000_000_000,
        epoch: new,
        keys,
    };
    let forged = b
        .forge(content, b.next_sequence().await, VersionVector::default())
        .await;
    assert_eq!(a.receive(vec![forged]).await.applied, 1);
    assert_eq!(a.bound(x_id).await, Some(1_000_000_000));

    a.engine.revoke(x_id).await.unwrap();
    let seen = a.state().await.seen(x_id);
    assert_eq!(a.bound(x_id).await, Some(seen));
    let after = x
        .forge_record(
            Uuid::new_v4(),
            x.next_sequence().await + 10,
            VersionVector::default(),
        )
        .await;
    assert_eq!(a.receive(vec![after]).await.rejected, 1);
}

#[tokio::test]
async fn a_sequence_jump_opens_no_window_after_revocation() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    let x_id = x.id().await;
    let jump = x
        .forge_record(Uuid::new_v4(), 1_000_000, VersionVector::default())
        .await;
    assert_eq!(a.receive(vec![jump]).await.applied, 1);
    a.engine.revoke(x_id).await.unwrap();
    assert_eq!(a.bound(x_id).await, Some(1_000_000));

    let skipped = x
        .forge_record(Uuid::new_v4(), 999_000, VersionVector::default())
        .await;
    let report = a.receive(vec![skipped]).await;
    assert_eq!((report.applied, report.rejected), (0, 1));
}

#[tokio::test]
async fn the_revocation_bound_ignores_numbers_written_by_others() {
    let peers = group(3).await;
    let (a, x, b) = (&peers[0], &peers[1], &peers[2]);
    let x_id = x.id().await;
    // B writes a history that claims far more of X than X ever sent.
    let mut version = VersionVector::default();
    version.set(x_id, 1_000_000_000);
    let inflated = b
        .forge_record(Uuid::new_v4(), b.next_sequence().await, version)
        .await;
    assert_eq!(a.receive(vec![inflated]).await.applied, 1);

    a.engine.revoke(x_id).await.unwrap();
    let seen = a.state().await.seen(x_id);
    assert!(seen < 100);
    assert_eq!(a.bound(x_id).await, Some(seen));
    let later = x
        .forge_record(Uuid::new_v4(), seen + 1, VersionVector::default())
        .await;
    assert_eq!(a.receive(vec![later]).await.rejected, 1);
}

#[tokio::test]
async fn state_from_an_earlier_version_still_loads() {
    let peers = group(2).await;
    let (a, x) = (&peers[0], &peers[1]);
    x.put(Uuid::new_v4(), "seen").await;
    a.hear(&[x]).await;
    let state = a.state().await;
    let x_id = x.id().await;
    let expected = state.seen(x_id);
    assert!(expected > 0);
    let old = to_bytes(&(
        &state.identity,
        state.sequence,
        &state.members,
        &state.ring,
        &state.grants,
    ))
    .unwrap();
    let mut tx = a.engine.store.sync_tx().await.unwrap();
    let sealed = a.engine.vault.seal(STATE_CONTEXT, &old).unwrap();
    tx.set_setting(STATE, &sealed).await.unwrap();
    tx.commit().await.unwrap();

    let loaded = a.state().await;
    assert_eq!(loaded.seen(x_id), expected);
    assert_eq!(loaded.members.len(), 2);
    assert!(loaded.revokers.is_empty());
}
