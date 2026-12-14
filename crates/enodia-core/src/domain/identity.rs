use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::{Zeroize, ZeroizeOnDrop};

/// Full identity, secret included. Only ever serialized into the vault.
#[derive(Clone, Serialize, Deserialize)]
pub struct Identity {
    pub id: Uuid,
    pub name: String,
    pub credential: Credential,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Credential {
    Password {
        password: String,
    },
    Key {
        /// OpenSSH private key. May itself be passphrase protected.
        private_key: String,
        passphrase: Option<String>,
        #[zeroize(skip)]
        public_key: String,
        #[zeroize(skip)]
        algorithm: String,
        #[zeroize(skip)]
        fingerprint: String,
    },
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Password { .. } => f.write_str("Password(<redacted>)"),
            Self::Key { fingerprint, .. } => write!(f, "Key({fingerprint}, <redacted>)"),
        }
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("id", &self.id)
            .field("credential", &self.credential)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityKind {
    Password,
    Key,
}

/// What the UI may see.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentitySummary {
    pub id: Uuid,
    pub name: String,
    pub kind: IdentityKind,
    pub algorithm: Option<String>,
    pub fingerprint: Option<String>,
    pub public_key: Option<String>,
    pub host_count: usize,
}

impl Identity {
    pub fn summary(&self, host_count: usize) -> IdentitySummary {
        let (kind, algorithm, fingerprint, public_key) = match &self.credential {
            Credential::Password { .. } => (IdentityKind::Password, None, None, None),
            Credential::Key {
                public_key,
                algorithm,
                fingerprint,
                ..
            } => (
                IdentityKind::Key,
                Some(algorithm.clone()),
                Some(fingerprint.clone()),
                Some(public_key.clone()),
            ),
        };
        IdentitySummary {
            id: self.id,
            name: self.name.clone(),
            kind,
            algorithm,
            fingerprint,
            public_key,
            host_count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_prints_secrets() {
        let identity = Identity {
            id: Uuid::nil(),
            name: "n".into(),
            credential: Credential::Key {
                private_key: "TOPSECRET".into(),
                passphrase: Some("HUNTER2".into()),
                public_key: "pk".into(),
                algorithm: "ssh-ed25519".into(),
                fingerprint: "SHA256:x".into(),
            },
        };
        let text = format!("{identity:?}");
        assert!(!text.contains("TOPSECRET") && !text.contains("HUNTER2"));
    }
}
