use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use enodia_core::{Error, Result};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

/// 256-bit symmetric key, wiped on drop.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SecretKey([u8; 32]);

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretKey(<redacted>)")
    }
}

impl SecretKey {
    pub fn random() -> Result<Self> {
        Ok(Self(random_bytes()?))
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self> {
        bytes
            .try_into()
            .map(Self)
            .map_err(|_| Error::internal("Invalid key length."))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Independent key for one purpose.
    pub fn derive(&self, context: &str) -> Result<Self> {
        let mut out = [0; 32];
        Hkdf::<Sha256>::new(None, &self.0)
            .expand(context.as_bytes(), &mut out)
            .map_err(|_| Error::internal("Key derivation failed."))?;
        Ok(Self(out))
    }
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut out = [0; N];
    getrandom::fill(&mut out)
        .map_err(|_| Error::internal("The system random generator is unavailable."))?;
    Ok(out)
}

/// XChaCha20-Poly1305 with a random nonce. Output is `nonce || ciphertext`.
pub fn seal(key: &SecretKey, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let nonce: [u8; NONCE_LEN] = random_bytes()?;
    let ciphertext = XChaCha20Poly1305::new(key.as_bytes().into())
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| Error::internal("Encryption failed."))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn open(key: &SecretKey, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let damaged = || Error::storage("Encrypted data is damaged or was tampered with.");
    if sealed.len() < NONCE_LEN + TAG_LEN {
        return Err(damaged());
    }
    let (nonce, ciphertext) = sealed.split_at(NONCE_LEN);
    let nonce: [u8; NONCE_LEN] = nonce.try_into().map_err(|_| damaged())?;
    XChaCha20Poly1305::new(key.as_bytes().into())
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| damaged())
}

/// Argon2id parameters, stored next to what they protect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub salt: [u8; 16],
}

impl KdfParams {
    pub fn recommended() -> Result<Self> {
        Ok(Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 4,
            salt: random_bytes()?,
        })
    }

    pub fn derive(&self, password: &str) -> Result<SecretKey> {
        // Bounds both ways: a tampered file must not weaken the KDF or
        // exhaust memory.
        let sane = (19 * 1024..=1024 * 1024).contains(&self.memory_kib)
            && (2..=20).contains(&self.iterations)
            && (1..=16).contains(&self.parallelism);
        if !sane {
            return Err(Error::storage("Unsupported key derivation parameters."));
        }
        let params = Params::new(self.memory_kib, self.iterations, self.parallelism, Some(32))
            .map_err(|_| Error::storage("Unsupported key derivation parameters."))?;
        let mut out = [0; 32];
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(password.as_bytes(), &self.salt, &mut out)
            .map_err(|_| Error::internal("Key derivation failed."))?;
        Ok(SecretKey(out))
    }
}
