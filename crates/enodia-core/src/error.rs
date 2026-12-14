use serde::{Deserialize, Serialize};

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Stable, machine-readable error codes shared by IPC and the server API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidInput,
    NotFound,
    Conflict,
    VaultLocked,
    VaultUnavailable,
    WrongPassword,
    HostKeyUnknown,
    HostKeyChanged,
    AuthenticationFailed,
    CredentialRequired,
    PassphraseRequired,
    Unreachable,
    Timeout,
    Cancelled,
    Disconnected,
    Unsupported,
    PermissionDenied,
    AlreadyExists,
    LimitExceeded,
    Storage,
    Internal,
}

/// Error whose `message` is always safe to show: adapters must not put
/// credentials, terminal contents or private paths in it.
#[derive(Debug, Clone, thiserror::Error, Serialize, Deserialize)]
#[error("{message}")]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    /// Present for `HostKeyUnknown` and `HostKeyChanged`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_key: Option<Box<HostKeyDetails>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKeyDetails {
    pub address: String,
    pub port: u16,
    pub algorithm: String,
    /// OpenSSH-style `SHA256:…` fingerprint.
    pub fingerprint: String,
    /// Public key in OpenSSH format, needed to trust it.
    pub public_key: String,
    /// Fingerprint previously trusted for this endpoint, when it changed.
    pub previous_fingerprint: Option<String>,
}

impl Error {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let retryable = matches!(
            code,
            ErrorCode::Unreachable | ErrorCode::Timeout | ErrorCode::Disconnected
        );
        Self {
            code,
            message: message.into(),
            retryable,
            host_key: None,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidInput, message)
    }

    pub fn not_found(what: &str) -> Self {
        Self::new(ErrorCode::NotFound, format!("{what} not found."))
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }

    pub fn storage(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Storage, message)
    }

    pub fn locked() -> Self {
        Self::new(
            ErrorCode::VaultLocked,
            "Unlock your vault to access credentials.",
        )
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "Operation cancelled.")
    }
}
