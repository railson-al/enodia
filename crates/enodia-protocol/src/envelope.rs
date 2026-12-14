use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use enodia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{VersionVector, encode, limits};

/// Version of the encrypted content. Newer ones are refused, not guessed.
pub const SCHEMA: u32 = 1;

const SIGNATURE: &[u8] = b"enodia/envelope/signature/v1\0";
const AAD: &[u8] = b"enodia/envelope/aad/v1\0";
const CHALLENGE: &[u8] = b"enodia/server/challenge/v1\0";

/// Generation of the sync key. The highest one encrypts new changes. The id
/// tells apart two devices that rotated at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Epoch {
    pub number: u64,
    pub id: Uuid,
}

/// Public identity of a device. The name is only ever sent encrypted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: Uuid,
    pub signing: [u8; 32],
    pub exchange: [u8; 32],
}

impl Device {
    pub fn validate(&self) -> Result<()> {
        let key = VerifyingKey::from_bytes(&self.signing).map_err(|_| bad_device())?;
        if key.is_weak() || self.id.is_nil() {
            return Err(bad_device());
        }
        Ok(())
    }
}

fn bad_device() -> Error {
    Error::invalid("This device identity is not valid.")
}

/// What the server and peers can read. All of it is authenticated twice: by
/// the signature and as associated data of the ciphertext.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub op_id: Uuid,
    pub entity_id: Uuid,
    /// Membership and key changes, which are never compacted. The kind of any
    /// other record is inside the ciphertext.
    pub control: bool,
    pub device_id: Uuid,
    pub sequence: u64,
    pub version: VersionVector,
    pub epoch: Epoch,
    pub schema: u32,
}

impl Header {
    pub fn aad(&self) -> Result<Vec<u8>> {
        Ok([AAD, &encode(self)?].concat())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    pub header: Header,
    /// `nonce || ciphertext`, XChaCha20-Poly1305.
    pub sealed: Vec<u8>,
    pub signature: Vec<u8>,
}

fn signed_bytes(header: &Header, sealed: &[u8]) -> Result<Vec<u8>> {
    Ok([SIGNATURE, &encode(&(header, sealed))?].concat())
}

impl Envelope {
    pub fn sign(header: Header, sealed: Vec<u8>, key: &SigningKey) -> Result<Self> {
        let signature = key
            .sign(&signed_bytes(&header, &sealed)?)
            .to_bytes()
            .to_vec();
        Ok(Self {
            header,
            sealed,
            signature,
        })
    }

    /// Structure only: cheap checks before any cryptography.
    pub fn validate(&self) -> Result<()> {
        let header = &self.header;
        let valid = self.sealed.len() <= limits::ENVELOPE
            && self.signature.len() == 64
            && header.sequence > 0
            && header.sequence < u64::MAX
            && header.version.len() <= limits::DEVICES
            // The operation is the last event in its own history.
            && header.version.get(header.device_id) == header.sequence;
        if !valid {
            return Err(Error::invalid("A change has an invalid structure."));
        }
        Ok(())
    }

    /// Checks structure and signature against the author's key.
    pub fn verify(&self, signing: &[u8; 32]) -> Result<()> {
        self.validate()?;
        let forged = || Error::invalid("A change has an invalid signature.");
        let key = VerifyingKey::from_bytes(signing).map_err(|_| forged())?;
        let signature = Signature::from_slice(&self.signature).map_err(|_| forged())?;
        key.verify_strict(&signed_bytes(&self.header, &self.sealed)?, &signature)
            .map_err(|_| forged())
    }
}

fn challenge_bytes(audience: &str, device: Uuid, challenge: &[u8; 32]) -> Vec<u8> {
    let length = u32::try_from(audience.len())
        .unwrap_or(u32::MAX)
        .to_le_bytes();
    [
        CHALLENGE,
        &length,
        audience.as_bytes(),
        device.as_bytes(),
        challenge,
    ]
    .concat()
}

/// Proves possession of the device key to one server. `audience` is the host
/// the device connected to, so another server cannot reuse the answer.
pub fn sign_challenge(
    key: &SigningKey,
    audience: &str,
    device: Uuid,
    challenge: &[u8; 32],
) -> Vec<u8> {
    key.sign(&challenge_bytes(audience, device, challenge))
        .to_bytes()
        .to_vec()
}

pub fn verify_challenge(
    signing: &[u8; 32],
    audience: &str,
    device: Uuid,
    challenge: &[u8; 32],
    signature: &[u8],
) -> bool {
    let (Ok(key), Ok(signature)) = (
        VerifyingKey::from_bytes(signing),
        Signature::from_slice(signature),
    ) else {
        return false;
    };
    key.verify_strict(&challenge_bytes(audience, device, challenge), &signature)
        .is_ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn envelope(key: &SigningKey) -> Envelope {
        let device_id = Uuid::from_u128(7);
        let mut version = VersionVector::default();
        version.set(device_id, 3);
        let header = Header {
            op_id: Uuid::from_u128(1),
            entity_id: Uuid::from_u128(2),
            control: false,
            device_id,
            sequence: 3,
            version,
            epoch: Epoch {
                number: 1,
                id: Uuid::from_u128(9),
            },
            schema: SCHEMA,
        };
        Envelope::sign(header, vec![1; 60], key).unwrap()
    }

    #[test]
    fn every_field_is_covered_by_the_signature() {
        let key = SigningKey::from_bytes(&[5; 32]);
        let public = key.verifying_key().to_bytes();
        let good = envelope(&key);
        good.verify(&public).unwrap();
        assert!(
            good.verify(&SigningKey::from_bytes(&[6; 32]).verifying_key().to_bytes())
                .is_err()
        );
        let mutations: [fn(&mut Envelope); 9] = [
            |e| e.header.op_id = Uuid::nil(),
            |e| e.header.entity_id = Uuid::nil(),
            |e| e.header.control = true,
            |e| e.header.version.set(Uuid::from_u128(8), 1),
            |e| e.header.epoch.number += 1,
            |e| e.header.schema += 1,
            |e| e.sealed[0] ^= 1,
            |e| e.signature[0] ^= 1,
            |e| {
                e.header.sequence += 1;
                e.header.version.set(e.header.device_id, 4);
            },
        ];
        for (index, mutate) in mutations.iter().enumerate() {
            let mut bad = good.clone();
            mutate(&mut bad);
            assert!(bad.verify(&public).is_err(), "mutation {index}");
        }
        let mut inconsistent = good.clone();
        inconsistent.header.sequence = 9;
        assert!(inconsistent.validate().is_err());

        let bytes = crate::to_bytes(&good).unwrap();
        assert_eq!(crate::from_bytes::<Envelope>(&bytes).unwrap(), good);
        assert!(crate::from_bytes::<Envelope>(&[bytes.as_slice(), &[0]].concat()).is_err());
        for end in 0..bytes.len() {
            assert!(crate::from_bytes::<Envelope>(&bytes[..end]).is_err());
        }
    }

    #[test]
    fn challenges_are_bound_to_server_and_device() {
        let key = SigningKey::from_bytes(&[5; 32]);
        let public = key.verifying_key().to_bytes();
        let id = Uuid::from_u128(1);
        let proof = sign_challenge(&key, "sync.example", id, &[1; 32]);
        assert!(verify_challenge(
            &public,
            "sync.example",
            id,
            &[1; 32],
            &proof
        ));
        assert!(!verify_challenge(
            &public,
            "evil.example",
            id,
            &[1; 32],
            &proof
        ));
        assert!(!verify_challenge(
            &public,
            "sync.example",
            Uuid::from_u128(2),
            &[1; 32],
            &proof
        ));
        assert!(!verify_challenge(
            &public,
            "sync.example",
            id,
            &[2; 32],
            &proof
        ));
    }
}
