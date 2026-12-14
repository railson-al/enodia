//! HTTP contract, version 1. JSON unless noted; envelopes travel in the binary
//! encoding of [`crate::to_bytes`]. Errors are `enodia_core::Error` as JSON.

use enodia_core::{Error, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Device, Envelope};

/// Host, and port unless it is the default, of a server address. Login
/// answers are bound to it. `https` is required outside this computer.
pub fn audience(url: &str) -> Result<String> {
    let invalid = || {
        Error::invalid(
            "The server address must look like https://sync.example.com. Only this computer may use http.",
        )
    };
    let (secure, rest) = match url.trim().split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) => (false, rest),
        _ => return Err(invalid()),
    };
    let authority = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => {
            let port: u16 = port.parse().map_err(|_| invalid())?;
            (host.to_owned(), Some(port))
        }
        _ => (authority, None),
    };
    let plain = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .map_or_else(
            || {
                !host.is_empty()
                    && host
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
            },
            |ip| ip.parse::<std::net::Ipv6Addr>().is_ok(),
        );
    let local = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    if !plain || !(secure || local) {
        return Err(invalid());
    }
    Ok(match port {
        Some(port) if port != if secure { 443 } else { 80 } => format!("{host}:{port}"),
        _ => host,
    })
}

/// `POST /v1/bootstrap`. Works once, on an empty server.
#[derive(Serialize, Deserialize)]
pub struct Bootstrap {
    pub token: Zeroizing<String>,
    pub device: Device,
}

/// `POST /v1/auth/challenge`
#[derive(Debug, Serialize, Deserialize)]
pub struct ChallengeRequest {
    pub device_id: Uuid,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Challenge {
    pub challenge: [u8; 32],
}

/// `POST /v1/auth/token`
#[derive(Debug, Serialize, Deserialize)]
pub struct TokenRequest {
    pub device_id: Uuid,
    pub challenge: [u8; 32],
    pub signature: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub struct Token {
    pub token: Zeroizing<String>,
    pub expires_in_seconds: u64,
}

/// `GET /v1/devices`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisteredDevice {
    pub id: Uuid,
    pub revoked: bool,
}

/// `GET /v1/info`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerInfo {
    pub version: String,
    pub relay: bool,
    pub managed_sessions: bool,
}

/// `GET /v1/sync/pull?cursor=…`, binary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    /// Identity of the log the cursor belongs to.
    pub log_id: Uuid,
    pub envelopes: Vec<Envelope>,
    pub next: u64,
    /// Position of the last entry. Less than a known cursor means the log
    /// went back in time.
    pub head: u64,
}

/// `POST /v1/sync/push`, binary. All or nothing, and safe to repeat.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Push {
    pub envelopes: Vec<Envelope>,
}

/// First message on `WSS /v1/relay`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RelayTarget {
    pub host: String,
    pub port: u16,
}

/// `POST /v1/sessions`. Sent only after the user chose a managed session.
#[derive(Serialize, Deserialize)]
pub struct ManagedRequest {
    /// Chosen by the device, so a lost answer cannot hide a session.
    pub id: Uuid,
    pub title: String,
    pub target: RelayTarget,
    pub username: String,
    /// Public key the user trusts for the host. The server refuses others.
    pub trusted_key: Option<String>,
    /// Absent while there is no trusted key: the server then only reports
    /// the key of the host.
    pub credential: Option<ManagedCredential>,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ManagedCredential {
    Password {
        password: Zeroizing<String>,
    },
    Key {
        private_key: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManagedSession {
    pub id: Uuid,
    pub title: String,
    pub target: RelayTarget,
    pub username: String,
    pub attached: usize,
    /// Seconds left before a detached session ends.
    pub expires_in_seconds: Option<u64>,
}

/// Text messages on `WSS /v1/sessions/{id}`. Binary ones are terminal input
/// from the client, and `cursor u64 LE | gap u8 | data` from the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ManagedControl {
    /// First message of the client. Output restarts at `cursor`.
    Attach {
        cursor: Option<u64>,
        cols: u16,
        rows: u16,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
    TakeControl,
    /// From the server: who types and resizes.
    Controller {
        is_you: bool,
    },
    /// From the server, before it closes: the shell ended.
    Ended {
        exit_code: Option<u32>,
        error: Option<Error>,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn server_addresses() {
        for (url, expected) in [
            ("https://Sync.Example.com/", "sync.example.com"),
            ("https://sync.example.com:443", "sync.example.com"),
            ("https://sync.example.com:8443", "sync.example.com:8443"),
            ("http://127.0.0.1:8470", "127.0.0.1:8470"),
            ("http://[::1]:8470/", "[::1]:8470"),
        ] {
            assert_eq!(audience(url).unwrap(), expected);
        }
        for url in [
            "http://sync.example.com",
            "http://localhost.evil.com",
            "sync.example.com",
            "https://",
            "https://a/b",
            "https://user@host",
            "https://host?x",
            "https://host:port",
            "ftp://host",
        ] {
            assert!(audience(url).is_err(), "{url}");
        }
    }
}
