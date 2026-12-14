//! Key generation, import and export.

use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Credential, KnownHost},
    error::HostKeyDetails,
};
use russh::keys::{
    Algorithm, HashAlg, PrivateKey, PublicKey, decode_secret_key, ssh_key::LineEnding,
};
use zeroize::Zeroizing;

const MAX_KEY_FILE: usize = 64 * 1024;
const MIN_RSA_BITS: u32 = 2048;

/// New Ed25519 key. The vault protects it, so it carries no passphrase.
pub fn generate(comment: &str) -> Result<Credential> {
    let mut key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519)
        .map_err(|_| Error::internal("Could not generate the key."))?;
    key.set_comment(comment);
    let pem = key
        .to_openssh(LineEnding::LF)
        .map_err(|_| Error::internal("Could not encode the key."))?;
    credential(pem, None, key.public_key())
}

/// Validates a private key and its passphrase before it is stored.
pub fn import(private_key: &str, passphrase: Option<&str>) -> Result<Credential> {
    if private_key.len() > MAX_KEY_FILE {
        return Err(Error::invalid(
            "This file is too large to be a private key.",
        ));
    }
    let passphrase = passphrase.filter(|p| !p.is_empty());
    let key = decode(private_key, passphrase)?;
    if let Some(rsa) = key.public_key().key_data().rsa()
        && rsa.key_size() < MIN_RSA_BITS
    {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "RSA keys shorter than 2048 bits are not supported.",
        ));
    }
    credential(
        Zeroizing::new(private_key.to_owned()),
        passphrase,
        key.public_key(),
    )
}

pub(crate) fn decode(private_key: &str, passphrase: Option<&str>) -> Result<PrivateKey> {
    decode_secret_key(private_key, passphrase).map_err(|error| {
        let encrypted = matches!(error, russh::keys::Error::KeyIsEncrypted)
            || private_key.contains("ENCRYPTED")
            || PrivateKey::from_openssh(private_key).is_ok_and(|k| k.is_encrypted());
        match (encrypted, passphrase) {
            (true, None) => Error::new(
                ErrorCode::PassphraseRequired,
                "This key is protected. Enter its passphrase.",
            ),
            (true, Some(_)) => Error::new(ErrorCode::WrongPassword, "Wrong key passphrase."),
            _ => Error::invalid("This is not a supported private key."),
        }
    })
}

fn credential(
    private_key: Zeroizing<String>,
    passphrase: Option<&str>,
    public: &PublicKey,
) -> Result<Credential> {
    Ok(Credential::Key {
        private_key: private_key.to_string(),
        passphrase: passphrase.map(ToOwned::to_owned),
        public_key: public
            .to_openssh()
            .map_err(|_| Error::internal("Could not encode the key."))?,
        algorithm: public.algorithm().to_string(),
        fingerprint: fingerprint(public),
    })
}

pub fn fingerprint(key: &PublicKey) -> String {
    key.fingerprint(HashAlg::Sha256).to_string()
}

/// Builds the trust record from the key itself. The fingerprint and algorithm
/// in `details` are what the user saw, so they must match the key.
pub fn known_host(details: &HostKeyDetails) -> Result<KnownHost> {
    let key = PublicKey::from_openssh(&details.public_key)
        .map_err(|_| Error::invalid("This host key could not be read."))?;
    if fingerprint(&key) != details.fingerprint {
        return Err(Error::invalid(
            "The host key does not match its fingerprint.",
        ));
    }
    Ok(KnownHost {
        id: KnownHost::id_for(&details.address, details.port),
        address: details.address.clone(),
        port: details.port,
        algorithm: key.algorithm().to_string(),
        fingerprint: details.fingerprint.clone(),
        public_key: details.public_key.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_then_import() {
        let Credential::Key {
            private_key,
            fingerprint,
            ..
        } = &generate("me@laptop").unwrap()
        else {
            panic!("expected a key");
        };
        let imported = import(private_key, None).unwrap();
        let Credential::Key {
            fingerprint: again,
            algorithm,
            ..
        } = &imported
        else {
            panic!("expected a key");
        };
        assert_eq!(fingerprint, again);
        assert_eq!(algorithm, "ssh-ed25519");
    }

    #[test]
    fn protected_keys_ask_for_the_passphrase() {
        let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
        let locked = key.encrypt(&mut rand::rng(), "opensesame").unwrap();
        let pem = locked.to_openssh(LineEnding::LF).unwrap();
        assert_eq!(
            import(&pem, None).unwrap_err().code,
            ErrorCode::PassphraseRequired
        );
        assert_eq!(
            import(&pem, Some("nope")).unwrap_err().code,
            ErrorCode::WrongPassword
        );
        assert!(import(&pem, Some("opensesame")).is_ok());
        assert_eq!(
            import("garbage", None).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }
}
