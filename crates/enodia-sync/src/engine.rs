use std::collections::BTreeSet;

use crypto_box::aead::OsRng;
use enodia_core::{Error, ErrorCode, Result, domain::RecordKind, ports::Change};
use enodia_protocol::{
    Device, Envelope, Epoch, Header, Relation, SCHEMA, VersionVector, api::Page, from_bytes,
    limits, to_bytes,
};
use enodia_storage::{
    ConflictRow, LogEntry, RemoteCursor, Store, StoredRecord, SyncTx, record_context,
};
use enodia_vault::{SecretKey, Vault, open, random_bytes, seal};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::state::{DeviceIdentity, LegacyState, Member, RingKey, State, Welcome, check_name};

const STATE: &str = "sync_state";
const STATE_CONTEXT: &str = "enodia/sync/state/v1";
/// Where the identity of this device's own log is kept. Turning sync off
/// forgets it, so the next log is never taken for this one.
const OWN_LOG: &str = "self";
const QUARANTINE: usize = 1000;
/// Keys accepted from other devices. This device may create as many again,
/// so that keys planted by another device never block a revocation.
const EPOCHS: usize = 1024;

type SealedKeys = Vec<(Uuid, Vec<u8>)>;

#[cfg(test)]
mod tests;

/// Plaintext of an envelope.
#[derive(Serialize, Deserialize)]
enum Content {
    Record {
        kind: String,
        id: Uuid,
        /// `None` deletes it.
        payload: Option<Zeroizing<Vec<u8>>>,
    },
    AddDevice {
        device: Device,
        name: String,
        epochs: Vec<Epoch>,
    },
    /// Revocation and the key that replaces the ones the device knows.
    Revoke {
        device: Uuid,
        last_sequence: u64,
        epoch: Epoch,
        keys: SealedKeys,
    },
    /// Keys for members that did not have them.
    Grant { epoch: Epoch, keys: SealedKeys },
}

impl Content {
    fn is_control(&self) -> bool {
        !matches!(self, Self::Record { .. })
    }
}

enum Outcome {
    Applied,
    Ignored,
    Conflict,
    Rejected,
    /// The author, key or format is not known yet.
    Quarantined,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct IngestReport {
    pub applied: usize,
    pub conflicts: usize,
    /// Forged, altered, replayed or from a revoked device.
    pub rejected: usize,
    pub quarantined: usize,
    pub members_changed: bool,
}

impl IngestReport {
    fn count(&mut self, outcome: &Outcome) {
        match outcome {
            Outcome::Applied => self.applied += 1,
            Outcome::Conflict => self.conflicts += 1,
            Outcome::Rejected => self.rejected += 1,
            Outcome::Quarantined => self.quarantined += 1,
            Outcome::Ignored => {}
        }
    }

    pub(crate) fn add(&mut self, other: &Self) {
        self.applied += other.applied;
        self.conflicts += other.conflicts;
        self.rejected += other.rejected;
        self.quarantined = other.quarantined;
        self.members_changed |= other.members_changed;
    }
}

pub struct SyncStatus {
    pub device_id: Uuid,
    pub members: Vec<Member>,
    /// This device learned that it was revoked.
    pub revoked: bool,
}

pub struct ConflictVersion {
    pub op_id: Uuid,
    pub device_id: Uuid,
    pub payload: Option<Zeroizing<Vec<u8>>>,
}

pub struct Conflict {
    pub id: Uuid,
    pub kind: RecordKind,
    /// The version in use until the user decides.
    pub current: Option<Zeroizing<Vec<u8>>>,
    pub others: Vec<ConflictVersion>,
}

#[derive(Clone)]
pub struct SyncEngine {
    store: Store,
    vault: Vault,
}

fn conflict_context(op_id: Uuid) -> String {
    format!("enodia/sync/conflict/v1/{op_id}")
}

fn not_enabled() -> Error {
    Error::invalid("Sync is not set up on this device.")
}

fn revoked() -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        "This device was revoked. Turn sync off and pair it again to continue.",
    )
}

fn version(bytes: Option<&[u8]>) -> Result<VersionVector> {
    bytes.map_or_else(|| Ok(VersionVector::default()), from_bytes)
}

/// Authenticated by the envelope; the epoch is repeated so that a sealed key
/// cannot be presented as another one.
fn seal_key(device: &Device, epoch: Epoch, key: &[u8; 32]) -> Result<Vec<u8>> {
    let plain = Zeroizing::new(to_bytes(&(epoch, key))?);
    crypto_box::PublicKey::from(device.exchange)
        .seal(&mut OsRng, &plain)
        .map_err(|_| Error::internal("Encryption failed."))
}

fn unseal_key(
    identity: &DeviceIdentity,
    epoch: Epoch,
    sealed: &[u8],
) -> Option<Zeroizing<[u8; 32]>> {
    let plain = Zeroizing::new(identity.exchange_key().unseal(sealed).ok()?);
    let (inner, key): (Epoch, Zeroizing<[u8; 32]>) = from_bytes(&plain).ok()?;
    (inner == epoch).then_some(key)
}

impl SyncEngine {
    pub fn new(store: Store, vault: Vault) -> Self {
        Self { store, vault }
    }

    async fn load(&self, tx: &mut SyncTx) -> Result<Option<State>> {
        let Some(sealed) = tx.setting(STATE).await? else {
            return Ok(None);
        };
        let plain = Zeroizing::new(self.vault.open(STATE_CONTEXT, &sealed)?);
        if let Ok(state) = from_bytes::<State>(&plain) {
            return Ok(Some(state));
        }
        // Written by an earlier version: what was accepted is still in the log.
        let mut state = State::from(from_bytes::<LegacyState>(&plain)?);
        let ids: Vec<Uuid> = state.members.iter().map(|m| m.device.id).collect();
        for id in ids {
            if id != state.identity.id {
                let last = tx.last_sequence(id).await?;
                state.seen.insert(id, last);
            }
        }
        Ok(Some(state))
    }

    async fn require(&self, tx: &mut SyncTx) -> Result<State> {
        self.load(tx).await?.ok_or_else(not_enabled)
    }

    async fn require_active(&self, tx: &mut SyncTx) -> Result<State> {
        let state = self.require(tx).await?;
        if state.is_revoked() {
            return Err(revoked());
        }
        Ok(state)
    }

    async fn save(&self, tx: &mut SyncTx, state: &State) -> Result<()> {
        let plain = Zeroizing::new(to_bytes(state)?);
        tx.set_setting(STATE, &self.vault.seal(STATE_CONTEXT, &plain)?)
            .await
    }

    /// Readable while the vault is locked.
    pub async fn is_enabled(&self) -> Result<bool> {
        Ok(self.store.setting(STATE).await?.is_some())
    }

    pub async fn status(&self) -> Result<Option<SyncStatus>> {
        let mut tx = self.store.sync_tx().await?;
        Ok(self.load(&mut tx).await?.map(|state| SyncStatus {
            device_id: state.identity.id,
            revoked: state.is_revoked(),
            members: state.members,
        }))
    }

    pub async fn identity(&self) -> Result<DeviceIdentity> {
        let mut tx = self.store.sync_tx().await?;
        Ok(self.require(&mut tx).await?.identity)
    }

    /// Makes this the first device of a new group.
    pub async fn enable(&self, name: &str) -> Result<()> {
        self.start(State::found(DeviceIdentity::generate(name)?)?)
            .await
    }

    /// Enters the group of the device that sent `welcome`.
    pub async fn join(&self, identity: DeviceIdentity, welcome: Welcome) -> Result<()> {
        self.start(State::join(identity, welcome)?).await
    }

    async fn start(&self, mut state: State) -> Result<()> {
        let mut tx = self.store.sync_tx().await?;
        if tx.setting(STATE).await?.is_some() {
            return Err(Error::invalid("Sync is already set up on this device."));
        }
        for id in tx.record_ids().await? {
            let Some(record) = tx.record(id).await? else {
                continue;
            };
            // Nobody else knows about what was deleted before sync.
            if let Some(payload) = self.open_record(id, &record)? {
                self.write(&mut tx, &mut state, record.kind, id, Some(payload))
                    .await?;
            }
        }
        self.save(&mut tx, &state).await?;
        tx.commit().await
    }

    /// Forgets keys, devices and history. Local records are kept.
    pub async fn disable(&self) -> Result<()> {
        if !self.vault.is_unlocked() {
            return Err(Error::locked());
        }
        self.store.clear_sync(&[STATE]).await
    }

    /// Applies local changes and their envelopes in one transaction.
    pub async fn commit(&self, changes: Vec<Change>) -> Result<()> {
        let mut tx = self.store.sync_tx().await?;
        let mut state = self.load(&mut tx).await?.filter(|s| !s.is_revoked());
        for change in changes {
            let (kind, id, payload) = match change {
                Change::Put(record) => (record.kind, record.id, Some(record.payload)),
                Change::Delete { kind, id } => (kind, id, None),
            };
            if let Some(state) = &mut state {
                self.write(&mut tx, state, kind, id, payload).await?;
            } else {
                let version = tx.record(id).await?.and_then(|r| r.version);
                self.put(&mut tx, kind, id, payload.as_deref(), version)
                    .await?;
            }
        }
        if let Some(state) = &state {
            self.save(&mut tx, state).await?;
        }
        tx.commit().await
    }

    fn open_record(&self, id: Uuid, record: &StoredRecord) -> Result<Option<Zeroizing<Vec<u8>>>> {
        record
            .payload
            .as_ref()
            .map(|sealed| self.vault.open(&record_context(record.kind, id), sealed))
            .transpose()
    }

    async fn put(
        &self,
        tx: &mut SyncTx,
        kind: RecordKind,
        id: Uuid,
        payload: Option<&Vec<u8>>,
        version: Option<Vec<u8>>,
    ) -> Result<()> {
        let payload = payload
            .map(|p| self.vault.seal(&record_context(kind, id), p))
            .transpose()?;
        tx.put_record(
            id,
            &StoredRecord {
                kind,
                payload,
                version,
            },
        )
        .await
    }

    async fn write(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        kind: RecordKind,
        id: Uuid,
        payload: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<()> {
        let current = tx.record(id).await?;
        let mut history = VersionVector::default();
        match &current {
            Some(record) => {
                if record.version.is_some() && self.open_record(id, record)? == payload {
                    return Ok(());
                }
                history = version(record.version.as_deref())?;
            }
            None if payload.is_none() => return Ok(()),
            None => {}
        }
        self.write_over(tx, state, kind, id, payload, history).await
    }

    /// Writes a version that replaces everything in `history`.
    async fn write_over(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        kind: RecordKind,
        id: Uuid,
        payload: Option<Zeroizing<Vec<u8>>>,
        history: VersionVector,
    ) -> Result<()> {
        let entity = state.wire_id(id)?;
        let epoch = state.current()?.epoch;
        let content = Content::Record {
            kind: kind.as_str().to_owned(),
            id,
            payload: payload.clone(),
        };
        let version = self
            .author(tx, state, entity, &content, history, epoch)
            .await?;
        self.put(tx, kind, id, payload.as_deref(), Some(to_bytes(&version)?))
            .await
    }

    async fn author(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        entity_id: Uuid,
        content: &Content,
        mut version: VersionVector,
        epoch: Epoch,
    ) -> Result<VersionVector> {
        let me = state.identity.id;
        // Never below what the history already holds for this device, so a
        // new change always replaces it.
        state.sequence = state
            .sequence
            .max(version.get(me))
            .checked_add(1)
            .filter(|next| *next < u64::MAX)
            .ok_or_else(|| Error::internal("This device used all its sequence numbers."))?;
        version.set(me, state.sequence);
        let header = Header {
            op_id: Uuid::new_v4(),
            entity_id,
            control: content.is_control(),
            device_id: me,
            sequence: state.sequence,
            version: version.clone(),
            epoch,
            schema: SCHEMA,
        };
        let key = state
            .key(epoch)
            .ok_or_else(|| Error::internal("This device has no sync key."))?;
        let plain = Zeroizing::new(to_bytes(content)?);
        let sealed = seal(&key, &header.aad()?, &plain)?;
        if sealed.len() > limits::ENVELOPE {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This item is too large to sync.",
            ));
        }
        let envelope = Envelope::sign(header, sealed, &state.identity.signing_key())?;
        self.append(tx, &envelope, None).await?;
        Ok(version)
    }

    /// Adds an accepted envelope and drops those it replaces.
    async fn append(
        &self,
        tx: &mut SyncTx,
        envelope: &Envelope,
        origin: Option<&str>,
    ) -> Result<()> {
        let header = &envelope.header;
        if !header.control {
            for (op_id, bytes) in tx.log_versions(header.entity_id).await? {
                if header.version.covers(&from_bytes(&bytes)?) {
                    tx.remove_log(op_id).await?;
                }
            }
        }
        tx.add_log(
            &LogEntry {
                op_id: header.op_id,
                entity_id: header.entity_id,
                control: header.control,
                device_id: header.device_id,
                sequence: header.sequence,
                version: to_bytes(&header.version)?,
                envelope: to_bytes(envelope)?,
            },
            origin,
        )
        .await
    }

    /// Checks and applies envelopes from `origin`. The new cursor is stored in
    /// the same transaction, so an interruption repeats or skips nothing.
    pub async fn ingest(
        &self,
        origin: &str,
        envelopes: Vec<Envelope>,
        cursor: Option<&RemoteCursor>,
    ) -> Result<IngestReport> {
        let mut tx = self.store.sync_tx().await?;
        let mut state = self.require_active(&mut tx).await?;
        let mut report = IngestReport::default();
        for envelope in envelopes {
            let outcome = self
                .receive(&mut tx, &mut state, &envelope, origin, &mut report)
                .await?;
            report.count(&outcome);
        }
        // A new member or key may explain what was set aside before.
        for _ in 0..limits::DEVICES {
            let waiting = tx.take_quarantine().await?;
            let before = waiting.len();
            report.quarantined = 0;
            for (bytes, origin) in waiting {
                let envelope: Envelope = from_bytes(&bytes)?;
                let outcome = self
                    .receive(&mut tx, &mut state, &envelope, &origin, &mut report)
                    .await?;
                report.count(&outcome);
            }
            if report.quarantined == 0 || report.quarantined == before {
                break;
            }
        }
        self.maintain(&mut tx, &mut state).await?;
        self.save(&mut tx, &state).await?;
        if let Some(cursor) = cursor {
            tx.set_remote(origin, cursor).await?;
        }
        tx.commit().await?;
        Ok(report)
    }

    async fn receive(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        envelope: &Envelope,
        origin: &str,
        report: &mut IngestReport,
    ) -> Result<Outcome> {
        let outcome = self.process(tx, state, envelope, report).await?;
        let header = &envelope.header;
        match outcome {
            Outcome::Applied | Outcome::Conflict => {
                self.append(tx, envelope, Some(origin)).await?;
            }
            Outcome::Quarantined => {
                tx.quarantine(header.op_id, &to_bytes(envelope)?, origin, QUARANTINE)
                    .await?;
            }
            Outcome::Rejected => {
                tracing::warn!(device = %header.device_id, "refused a synced change");
            }
            Outcome::Ignored => {}
        }
        Ok(outcome)
    }

    async fn process(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        envelope: &Envelope,
        report: &mut IngestReport,
    ) -> Result<Outcome> {
        let header = &envelope.header;
        if envelope.validate().is_err() {
            return Ok(Outcome::Rejected);
        }
        let Some(member) = state.member(header.device_id) else {
            return Ok(Outcome::Quarantined);
        };
        if envelope.verify(&member.device.signing).is_err() {
            return Ok(Outcome::Rejected);
        }
        let bound = member.revoked;
        if header.schema > SCHEMA {
            return Ok(Outcome::Quarantined);
        }
        if tx.knows(header.op_id).await? {
            return Ok(Outcome::Ignored);
        }
        let me = state.identity.id;
        // Written after the revocation; only a concurrent revocation counts.
        let late = bound.is_some_and(|last| header.sequence > last);
        if bound.is_some() && !late && header.sequence <= state.seen(header.device_id) {
            // A revoked device reusing a sequence whose entry was compacted.
            return Ok(Outcome::Rejected);
        }
        if header.device_id != me && header.version.get(me) > state.sequence {
            // Claims changes of this device that it never made. Real ones
            // arrive with this device's own envelopes after a restore.
            return Ok(Outcome::Quarantined);
        }
        if tx
            .operation_at(header.device_id, header.sequence)
            .await?
            .is_some()
        {
            // Two changes with one sequence: the history was forked.
            return Ok(Outcome::Rejected);
        }
        let Some(key) = state.key(header.epoch) else {
            return Ok(Outcome::Quarantined);
        };
        let Ok(plain) = open(&key, &header.aad()?, &envelope.sealed) else {
            return Ok(Outcome::Rejected);
        };
        let Ok(content) = from_bytes::<Content>(&plain) else {
            return Ok(Outcome::Rejected);
        };
        if content.is_control() != header.control {
            return Ok(Outcome::Rejected);
        }
        if late {
            return self
                .late_revocation(tx, state, header, content, report)
                .await;
        }
        if header.device_id == me {
            // This profile was restored from an older copy.
            state.sequence = state.sequence.max(header.sequence);
        }
        let outcome = match content {
            Content::Record { kind, id, payload } => {
                let Some(kind) = RecordKind::parse(&kind) else {
                    return Ok(Outcome::Rejected);
                };
                if state.wire_id(id)? != header.entity_id {
                    return Ok(Outcome::Rejected);
                }
                self.merge(tx, header, kind, id, payload).await?
            }
            control => {
                let outcome = self.apply_control(tx, state, header, control).await?;
                report.members_changed |= matches!(outcome, Outcome::Applied);
                outcome
            }
        };
        if header.device_id != me
            && matches!(
                outcome,
                Outcome::Applied | Outcome::Conflict | Outcome::Ignored
            )
        {
            let seen = state.seen.entry(header.device_id).or_default();
            *seen = (*seen).max(header.sequence);
        }
        Ok(outcome)
    }

    /// A revoked device may still revoke the device that revoked it, if it
    /// did so before it learned of its own revocation: revocation wins over
    /// everything concurrent, so both end up revoked whatever the order of
    /// arrival. Its key is not taken; nothing else it sent after its
    /// revocation counts.
    async fn late_revocation(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        header: &Header,
        content: Content,
        report: &mut IngestReport,
    ) -> Result<Outcome> {
        let Content::Revoke {
            device,
            last_sequence,
            ..
        } = content
        else {
            return Ok(Outcome::Rejected);
        };
        let concurrent = state
            .revokers
            .get(&header.device_id)
            .is_some_and(|&(by, sequence)| by == device && last_sequence < sequence);
        if !concurrent {
            return Ok(Outcome::Rejected);
        }
        let revoked = self.exclude(tx, state, device, last_sequence).await?;
        for id in revoked {
            state
                .revokers
                .insert(id, (header.device_id, header.sequence));
        }
        report.members_changed = true;
        Ok(Outcome::Applied)
    }

    async fn merge(
        &self,
        tx: &mut SyncTx,
        header: &Header,
        kind: RecordKind,
        id: Uuid,
        payload: Option<Zeroizing<Vec<u8>>>,
    ) -> Result<Outcome> {
        let incoming = &header.version;
        let local = tx.record(id).await?;
        if local.as_ref().is_some_and(|r| r.kind != kind) {
            return Ok(Outcome::Rejected);
        }
        // Without a version it was deleted before sync was set up.
        let tracked = local.as_ref().filter(|r| r.version.is_some());
        let Some(local) = tracked else {
            self.put(tx, kind, id, payload.as_deref(), Some(to_bytes(incoming)?))
                .await?;
            return Ok(Outcome::Applied);
        };
        let mut ours = version(local.version.as_deref())?;
        match incoming.relation(&ours) {
            Relation::Before | Relation::Equal => return Ok(Outcome::Ignored),
            Relation::After => {
                for row in tx.conflicts(id).await? {
                    if incoming.covers(&from_bytes(&row.version)?) {
                        tx.remove_conflict(row.op_id).await?;
                    }
                }
                self.put(tx, kind, id, payload.as_deref(), Some(to_bytes(incoming)?))
                    .await?;
                return Ok(Outcome::Applied);
            }
            Relation::Concurrent => {}
        }
        if self.open_record(id, local)? == payload {
            ours.merge(incoming);
            self.put(tx, kind, id, payload.as_deref(), Some(to_bytes(&ours)?))
                .await?;
            return Ok(Outcome::Applied);
        }
        for row in tx.conflicts(id).await? {
            let known: VersionVector = from_bytes(&row.version)?;
            if known.covers(incoming) {
                return Ok(Outcome::Ignored);
            }
            if incoming.covers(&known) {
                tx.remove_conflict(row.op_id).await?;
            }
        }
        let plain = Zeroizing::new(to_bytes(&payload)?);
        tx.add_conflict(&ConflictRow {
            op_id: header.op_id,
            entity_id: id,
            device_id: header.device_id,
            version: to_bytes(incoming)?,
            payload: self.vault.seal(&conflict_context(header.op_id), &plain)?,
        })
        .await?;
        Ok(Outcome::Conflict)
    }

    async fn apply_control(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        header: &Header,
        content: Content,
    ) -> Result<Outcome> {
        match content {
            Content::AddDevice {
                device,
                name,
                epochs,
            } => {
                if device.validate().is_err() || check_name(&name).is_err() {
                    return Ok(Outcome::Rejected);
                }
                // Only epochs already known: this list must not announce new ones.
                let epochs: Vec<Epoch> = epochs
                    .into_iter()
                    .filter(|epoch| state.knows_epoch(*epoch))
                    .collect();
                match state.member(device.id) {
                    Some(known) if known.device != device => return Ok(Outcome::Rejected),
                    Some(_) => {}
                    None if state.members.len() >= limits::DEVICES => {
                        return Ok(Outcome::Rejected);
                    }
                    None => state.members.push(Member {
                        device: device.clone(),
                        name,
                        revoked: None,
                        added_by: (header.device_id, header.sequence),
                    }),
                }
                state
                    .grants
                    .extend(epochs.into_iter().map(|epoch| (epoch, device.id)));
            }
            Content::Revoke {
                device,
                last_sequence,
                epoch,
                keys,
            } => {
                if device == header.device_id {
                    // No device revokes itself; its bound would be its own choice.
                    return Ok(Outcome::Rejected);
                }
                if state.member(device).is_none() || !state.may_add_epoch(epoch) {
                    return Ok(Outcome::Quarantined);
                }
                let revoked = self.exclude(tx, state, device, last_sequence).await?;
                for id in revoked {
                    state
                        .revokers
                        .insert(id, (header.device_id, header.sequence));
                }
                accept_keys(state, header.device_id, epoch, keys);
            }
            Content::Grant { epoch, keys } => {
                if !state.may_add_epoch(epoch) {
                    return Ok(Outcome::Quarantined);
                }
                accept_keys(state, header.device_id, epoch, keys);
            }
            Content::Record { .. } => return Ok(Outcome::Rejected),
        }
        Ok(Outcome::Applied)
    }

    /// Revokes a device and whatever it added after its last accepted change,
    /// and returns the devices whose bound changed. A lower bound replaces a
    /// higher one.
    ///
    /// Changes already accepted here beyond that point would be refused by
    /// the others, so this device writes the current content as its own.
    async fn exclude(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        device: Uuid,
        last_sequence: u64,
    ) -> Result<Vec<Uuid>> {
        let mut changed = Vec::new();
        let mut pending = vec![(device, last_sequence)];
        while let Some((id, last)) = pending.pop() {
            let Some(member) = state.members.iter_mut().find(|m| m.device.id == id) else {
                continue;
            };
            if member.revoked.is_some_and(|known| known <= last) {
                continue;
            }
            member.revoked = Some(last);
            changed.push(id);
            pending.extend(
                state
                    .members
                    .iter()
                    .filter(|m| m.added_by.0 == id && m.added_by.1 > last)
                    .map(|m| (m.device.id, 0)),
            );
            if state.is_revoked() {
                return Ok(changed);
            }
            for record_id in tx.record_ids().await? {
                let Some(record) = tx.record(record_id).await? else {
                    continue;
                };
                let history = version(record.version.as_deref())?;
                if history.get(id) > last {
                    let payload = self.open_record(record_id, &record)?;
                    self.write_over(tx, state, record.kind, record_id, payload, history)
                        .await?;
                }
            }
        }
        Ok(changed)
    }

    /// Keeps two promises: every member has the keys this device is
    /// responsible for, and no revoked device has the current one.
    async fn maintain(&self, tx: &mut SyncTx, state: &mut State) -> Result<()> {
        if state.is_revoked() {
            return Ok(());
        }
        let current = state.current()?.epoch;
        let exposed = state
            .members
            .iter()
            .any(|m| m.revoked.is_some() && state.grants.contains(&(current, m.device.id)));
        if exposed {
            new_epoch(state)?;
        }
        let me = state.identity.id;
        for index in 0..state.ring.len() {
            let RingKey {
                epoch,
                key,
                created_here,
            } = state.ring[index].clone();
            let missing: Vec<Device> = state
                .active()
                .filter(|m| created_here || m.added_by.0 == me)
                .filter(|m| !state.grants.contains(&(epoch, m.device.id)))
                .map(|m| m.device.clone())
                .collect();
            if missing.is_empty() {
                continue;
            }
            let mut keys = Vec::new();
            for device in &missing {
                if device.id != me {
                    keys.push((device.id, seal_key(device, epoch, &key)?));
                }
                state.grants.insert((epoch, device.id));
            }
            if !keys.is_empty() {
                self.author_control(tx, state, &Content::Grant { epoch, keys })
                    .await?;
            }
        }
        Ok(())
    }

    /// Uses the first key, which every member has, so that a device missing
    /// the newer ones can read how to get them.
    async fn author_control(
        &self,
        tx: &mut SyncTx,
        state: &mut State,
        content: &Content,
    ) -> Result<()> {
        let epoch = match content {
            Content::AddDevice { .. } => state.current()?.epoch,
            _ => state.genesis()?.epoch,
        };
        let history = VersionVector::default();
        self.author(tx, state, Uuid::new_v4(), content, history, epoch)
            .await?;
        Ok(())
    }

    /// Adds a device the user approved and returns what it needs to join.
    pub async fn add_device(&self, device: Device, name: &str) -> Result<Welcome> {
        check_name(name)?;
        device.validate()?;
        let mut tx = self.store.sync_tx().await?;
        let mut state = self.require_active(&mut tx).await?;
        if state.members.len() >= limits::DEVICES {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This group has too many devices, including revoked ones.",
            ));
        }
        if state.member(device.id).is_some() {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "This device is already in the group.",
            ));
        }
        let epochs: Vec<Epoch> = state.ring.iter().map(|k| k.epoch).collect();
        let content = Content::AddDevice {
            device: device.clone(),
            name: name.to_owned(),
            epochs: epochs.clone(),
        };
        self.author_control(&mut tx, &mut state, &content).await?;
        state
            .grants
            .extend(epochs.into_iter().map(|epoch| (epoch, device.id)));
        state.members.push(Member {
            device,
            name: name.to_owned(),
            revoked: None,
            added_by: (state.identity.id, state.sequence),
        });
        self.save(&mut tx, &state).await?;
        tx.commit().await?;
        Ok(Welcome {
            members: state.members,
            ring: state.ring,
        })
    }

    /// Refuses the device's future changes and stops it from reading new
    /// ones. What it already downloaded cannot be erased.
    pub async fn revoke(&self, device: Uuid) -> Result<()> {
        let mut tx = self.store.sync_tx().await?;
        let mut state = self.require_active(&mut tx).await?;
        if device == state.identity.id {
            return Err(Error::invalid(
                "To remove this device, turn sync off here and revoke it from another device.",
            ));
        }
        let member = state
            .member(device)
            .ok_or_else(|| Error::not_found("Device"))?;
        let bound = member.revoked;
        let last_sequence = self.last_accepted(&mut tx, &state, device).await?;
        // Revoking again lowers a bound that another device set too high.
        if bound.is_some_and(|known| known <= last_sequence) {
            return Ok(());
        }
        let revoked = self
            .exclude(&mut tx, &mut state, device, last_sequence)
            .await?;
        let epoch = new_epoch(&mut state)?;
        let key = state.current()?.key.clone();
        let me = state.identity.id;
        let members: Vec<Device> = state.active().map(|m| m.device.clone()).collect();
        let mut keys = Vec::new();
        for member in &members {
            if member.id != me {
                keys.push((member.id, seal_key(member, epoch, &key)?));
            }
            state.grants.insert((epoch, member.id));
        }
        let content = Content::Revoke {
            device,
            last_sequence,
            epoch,
            keys,
        };
        self.author_control(&mut tx, &mut state, &content).await?;
        for id in revoked {
            state.revokers.insert(id, (me, state.sequence));
        }
        self.save(&mut tx, &state).await?;
        tx.commit().await
    }

    /// The last sequence this device accepted from `device`. Record versions
    /// are not used: any member can write a high number there.
    async fn last_accepted(&self, tx: &mut SyncTx, state: &State, device: Uuid) -> Result<u64> {
        Ok(state.seen(device).max(tx.last_sequence(device).await?))
    }

    pub async fn conflicts(&self) -> Result<Vec<Conflict>> {
        let rows = self.store.conflicts().await?;
        let mut tx = self.store.sync_tx().await?;
        let mut out: Vec<Conflict> = Vec::new();
        for row in rows {
            let payload = self.open_conflict(&row)?;
            let version = ConflictVersion {
                op_id: row.op_id,
                device_id: row.device_id,
                payload,
            };
            if let Some(last) = out.last_mut().filter(|c| c.id == row.entity_id) {
                last.others.push(version);
                continue;
            }
            let Some(record) = tx.record(row.entity_id).await? else {
                continue;
            };
            out.push(Conflict {
                id: row.entity_id,
                kind: record.kind,
                current: self.open_record(row.entity_id, &record)?,
                others: vec![version],
            });
        }
        Ok(out)
    }

    fn open_conflict(&self, row: &ConflictRow) -> Result<Option<Zeroizing<Vec<u8>>>> {
        from_bytes(
            &self
                .vault
                .open(&conflict_context(row.op_id), &row.payload)?,
        )
    }

    /// Ends a conflict with the current version, or with the one `keep`
    /// names. `seen` lists the versions the user was shown: one that arrived
    /// later is never discarded unseen.
    pub async fn resolve(&self, id: Uuid, keep: Option<Uuid>, seen: &[Uuid]) -> Result<()> {
        let mut tx = self.store.sync_tx().await?;
        let mut state = self.require_active(&mut tx).await?;
        let record = tx
            .record(id)
            .await?
            .ok_or_else(|| Error::not_found("Item"))?;
        let rows = tx.conflicts(id).await?;
        let shown: BTreeSet<_> = seen.iter().copied().collect();
        if rows.iter().map(|r| r.op_id).collect::<BTreeSet<_>>() != shown || rows.is_empty() {
            return Err(Error::new(
                ErrorCode::Conflict,
                "This conflict changed. Review it again.",
            ));
        }
        let mut history = version(record.version.as_deref())?;
        let mut payload = self.open_record(id, &record)?;
        if let Some(keep) = keep {
            let chosen = rows
                .iter()
                .find(|r| r.op_id == keep)
                .ok_or_else(|| Error::not_found("Version"))?;
            payload = self.open_conflict(chosen)?;
        }
        for row in &rows {
            history.merge(&from_bytes(&row.version)?);
            tx.remove_conflict(row.op_id).await?;
        }
        self.write_over(&mut tx, &mut state, record.kind, id, payload, history)
            .await?;
        self.save(&mut tx, &state).await?;
        tx.commit().await
    }

    /// Envelopes after `cursor`, the next cursor and the end of the log.
    pub async fn outgoing(
        &self,
        cursor: u64,
        exclude: Option<&str>,
    ) -> Result<(Vec<Envelope>, u64, u64)> {
        let (rows, next, head) = self
            .store
            .log_page(cursor, limits::BATCH, limits::BODY / 2, exclude)
            .await?;
        let envelopes = rows.iter().map(|b| from_bytes(b)).collect::<Result<_>>()?;
        Ok((envelopes, next, head))
    }

    /// This device's log as another device reads it.
    pub async fn page(&self, cursor: u64) -> Result<Page> {
        let mut tx = self.store.sync_tx().await?;
        self.require_active(&mut tx).await?;
        let log_id = match tx.remote(OWN_LOG).await?.log_id {
            Some(id) => id,
            None => {
                let id = Uuid::new_v4();
                let own = RemoteCursor {
                    log_id: Some(id),
                    ..RemoteCursor::default()
                };
                tx.set_remote(OWN_LOG, &own).await?;
                id
            }
        };
        tx.commit().await?;
        let (envelopes, next, head) = self.outgoing(cursor, None).await?;
        Ok(Page {
            log_id,
            envelopes,
            next,
            head,
        })
    }

    pub(crate) fn store(&self) -> &Store {
        &self.store
    }
}

fn new_epoch(state: &mut State) -> Result<Epoch> {
    if state.ring.len() >= 2 * EPOCHS {
        return Err(Error::new(
            ErrorCode::LimitExceeded,
            "This group changed its keys too many times. Set up sync again.",
        ));
    }
    let number = state
        .current()?
        .epoch
        .number
        .checked_add(1)
        .ok_or_else(|| Error::internal("This group changed its keys too many times."))?;
    let epoch = Epoch {
        number,
        id: Uuid::new_v4(),
    };
    state.ring.push(RingKey {
        epoch,
        key: Zeroizing::new(*SecretKey::from_slice(&random_bytes::<32>()?)?.as_bytes()),
        created_here: true,
    });
    Ok(epoch)
}

/// The caller checked that the epoch may be added. Its author knows the key,
/// so a revoked author makes the key exposed.
fn accept_keys(state: &mut State, author: Uuid, epoch: Epoch, keys: SealedKeys) {
    state.grants.insert((epoch, author));
    for (id, sealed) in keys {
        if state.member(id).is_none() {
            continue;
        }
        state.grants.insert((epoch, id));
        let known = state.ring.iter().any(|k| k.epoch == epoch);
        if id != state.identity.id || known || state.ring.len() >= EPOCHS {
            continue;
        }
        if let Some(key) = unseal_key(&state.identity, epoch, &sealed) {
            state.ring.push(RingKey {
                epoch,
                key,
                created_here: false,
            });
        }
    }
}
