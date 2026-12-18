use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use enodia_core::{Error, Result};
use enodia_protocol::{Device, Epoch, limits};
use enodia_vault::{SecretKey, random_bytes};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

/// Secret identity of this device. It exists only sealed by the vault.
#[derive(Clone, Serialize, Deserialize)]
pub struct DeviceIdentity {
    pub id: Uuid,
    pub name: String,
    signing: Zeroizing<[u8; 32]>,
    exchange: Zeroizing<[u8; 32]>,
}

pub(crate) fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
        return Err(Error::invalid(
            "Enter a device name of up to 100 characters.",
        ));
    }
    Ok(())
}

impl DeviceIdentity {
    pub fn generate(name: &str) -> Result<Self> {
        check_name(name)?;
        Ok(Self {
            id: Uuid::new_v4(),
            name: name.trim().to_owned(),
            signing: Zeroizing::new(random_bytes()?),
            exchange: Zeroizing::new(random_bytes()?),
        })
    }

    pub fn signing_key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.signing)
    }

    pub fn device(&self) -> Device {
        Device {
            id: self.id,
            signing: self.signing_key().verifying_key().to_bytes(),
            exchange: self.exchange_key().public_key().to_bytes(),
        }
    }

    pub(crate) fn exchange_key(&self) -> crypto_box::SecretKey {
        crypto_box::SecretKey::from_bytes(*self.exchange)
    }
}

/// A device of this user, as agreed by the devices themselves.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Member {
    pub device: Device,
    pub name: String,
    /// Last sequence accepted from a revoked device.
    pub revoked: Option<u64>,
    /// Device and sequence of the change that added it.
    pub added_by: (Uuid, u64),
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct RingKey {
    pub epoch: Epoch,
    pub key: Zeroizing<[u8; 32]>,
    /// This device made it, so it makes sure every member gets it.
    pub created_here: bool,
}

/// What a new device receives once its pairing is approved.
#[derive(Serialize, Deserialize)]
pub struct Welcome {
    pub(crate) members: Vec<Member>,
    pub(crate) ring: Vec<RingKey>,
}

impl Welcome {
    /// The device that approved `device`.
    pub fn added_by(&self, device: Uuid) -> Option<Uuid> {
        self.members
            .iter()
            .find(|m| m.device.id == device)
            .map(|m| m.added_by.0)
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct State {
    pub identity: DeviceIdentity,
    /// Last sequence used by this device.
    pub sequence: u64,
    pub members: Vec<Member>,
    pub ring: Vec<RingKey>,
    /// Who received which key. The author of a key is listed too.
    pub grants: BTreeSet<(Epoch, Uuid)>,
    /// Highest sequence accepted from each other device. Unlike the log, it
    /// is never compacted, so an old sequence cannot be used twice.
    pub seen: BTreeMap<Uuid, u64>,
    /// Author and sequence of the change that revoked each device here.
    pub revokers: BTreeMap<Uuid, (Uuid, u64)>,
}

/// Layout written before `seen` and `revokers` existed.
#[derive(Deserialize)]
pub(crate) struct LegacyState {
    identity: DeviceIdentity,
    sequence: u64,
    members: Vec<Member>,
    ring: Vec<RingKey>,
    grants: BTreeSet<(Epoch, Uuid)>,
}

impl From<LegacyState> for State {
    fn from(old: LegacyState) -> Self {
        Self {
            identity: old.identity,
            sequence: old.sequence,
            members: old.members,
            ring: old.ring,
            grants: old.grants,
            seen: BTreeMap::new(),
            revokers: BTreeMap::new(),
        }
    }
}

impl State {
    pub fn found(identity: DeviceIdentity) -> Result<Self> {
        let me = identity.id;
        let epoch = Epoch {
            number: 1,
            id: Uuid::new_v4(),
        };
        Ok(Self {
            members: vec![Member {
                device: identity.device(),
                name: identity.name.clone(),
                revoked: None,
                added_by: (me, 0),
            }],
            ring: vec![RingKey {
                epoch,
                key: Zeroizing::new(random_bytes()?),
                created_here: true,
            }],
            grants: BTreeSet::from([(epoch, me)]),
            sequence: 0,
            seen: BTreeMap::new(),
            revokers: BTreeMap::new(),
            identity,
        })
    }

    pub fn join(identity: DeviceIdentity, welcome: Welcome) -> Result<Self> {
        let invalid = || Error::invalid("The other device sent an invalid invitation.");
        let device = identity.device();
        let listed = welcome
            .members
            .iter()
            .any(|m| m.device == device && m.revoked.is_none());
        let ids: BTreeSet<_> = welcome.members.iter().map(|m| m.device.id).collect();
        if !listed
            || welcome.ring.is_empty()
            || welcome.members.len() > limits::DEVICES
            || ids.len() != welcome.members.len()
        {
            return Err(invalid());
        }
        for member in &welcome.members {
            member.device.validate()?;
        }
        let mut ring = welcome.ring;
        for key in &mut ring {
            key.created_here = false;
        }
        Ok(Self {
            grants: ring.iter().map(|k| (k.epoch, identity.id)).collect(),
            members: welcome.members,
            ring,
            sequence: 0,
            seen: BTreeMap::new(),
            revokers: BTreeMap::new(),
            identity,
        })
    }

    pub fn member(&self, id: Uuid) -> Option<&Member> {
        self.members.iter().find(|m| m.device.id == id)
    }

    pub fn active(&self) -> impl Iterator<Item = &Member> {
        self.members.iter().filter(|m| m.revoked.is_none())
    }

    pub fn is_revoked(&self) -> bool {
        self.member(self.identity.id)
            .is_none_or(|m| m.revoked.is_some())
    }

    /// Key for new changes.
    pub fn current(&self) -> Result<&RingKey> {
        self.ring
            .iter()
            .max_by_key(|k| k.epoch)
            .ok_or_else(|| Error::internal("This device has no sync key."))
    }

    /// The first key, which every member has. It protects nothing new.
    pub fn genesis(&self) -> Result<&RingKey> {
        self.ring
            .iter()
            .min_by_key(|k| k.epoch)
            .ok_or_else(|| Error::internal("This device has no sync key."))
    }

    /// Highest sequence accepted from `device`.
    pub fn seen(&self, device: Uuid) -> u64 {
        self.seen.get(&device).copied().unwrap_or(0)
    }

    /// Whether this epoch was received, created or announced to someone.
    pub fn knows_epoch(&self, epoch: Epoch) -> bool {
        self.ring.iter().any(|k| k.epoch == epoch) || self.grants.iter().any(|(e, _)| *e == epoch)
    }

    /// A new epoch comes right after one that is known. A higher number
    /// would let one device make every later key change impossible.
    pub fn may_add_epoch(&self, epoch: Epoch) -> bool {
        if self.knows_epoch(epoch) {
            return true;
        }
        let highest = self
            .ring
            .iter()
            .map(|k| k.epoch.number)
            .chain(self.grants.iter().map(|(e, _)| e.number))
            .max()
            .unwrap_or(0);
        epoch.number <= highest.saturating_add(1)
    }

    pub fn key(&self, epoch: Epoch) -> Option<SecretKey> {
        self.ring
            .iter()
            .find(|k| k.epoch == epoch)
            .and_then(|k| SecretKey::from_slice(&*k.key).ok())
    }

    /// Identifier of a record on the wire. Some record ids derive from their
    /// content, such as a host address, and a server could guess them.
    pub fn wire_id(&self, id: Uuid) -> Result<Uuid> {
        let key = SecretKey::from_slice(&*self.genesis()?.key)?;
        let derived = key.derive(&format!("enodia/sync/entity/v1/{id}"))?;
        Uuid::from_slice(&derived.as_bytes()[..16])
            .map_err(|_| Error::internal("Key derivation failed."))
    }
}
