use std::time::Duration;

use enodia_core::{Error, ErrorCode, Result, domain::KnownHost, error::HostKeyDetails};
use enodia_protocol::{
    api::{RelayTarget, audience},
    limits,
};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Version, header, redirect};
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};

use super::Socket;

pub(super) type Clean<'a> = &'a (dyn Fn(Error) -> Error + Sync);

/// Connection to one server. TLS certificates are checked by the operating
/// system's trust store, so a private CA installed there works.
#[derive(Clone)]
pub(crate) struct Http {
    client: reqwest::Client,
    url: String,
    audience: String,
}

pub(super) fn unreachable() -> Error {
    Error::new(
        ErrorCode::Unreachable,
        "Could not reach your server. Check its address, certificate and network.",
    )
}

fn unexpected() -> Error {
    Error::internal("The server sent an unexpected answer. Check its address and version.")
}

/// The error was written by the server: bound its message, and keep only
/// codes a server may send. Codes that make the app ask the user something,
/// such as trusting a host key or entering a password, come only from this
/// device, so a server must not be able to show those prompts.
pub(crate) fn shown(mut error: Error) -> Error {
    error.message = error
        .message
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    error.host_key = None;
    if !server_may_send(error.code) {
        error.code = ErrorCode::Internal;
    }
    error
}

/// For a managed session the server is the one that talks SSH, so only it can
/// report the key of `host`. The prompt is rebuilt for that host: the server
/// chooses the key, never the address or what was trusted before.
pub(super) fn shown_for_host(
    mut error: Error,
    host: &RelayTarget,
    trusted: Option<&KnownHost>,
) -> Error {
    let code = match trusted {
        None => ErrorCode::HostKeyUnknown,
        Some(_) => ErrorCode::HostKeyChanged,
    };
    let reported = error
        .host_key
        .take()
        .filter(|_| error.code == code)
        .and_then(|details| {
            enodia_ssh::keys::known_host(&HostKeyDetails {
                address: host.host.clone(),
                port: host.port,
                ..*details
            })
            .ok()
        })
        .filter(|key| trusted.is_none_or(|t| t.public_key != key.public_key));
    let mut error = shown(error);
    if let Some(key) = reported {
        error.code = code;
        error.host_key = Some(Box::new(HostKeyDetails {
            address: key.address,
            port: key.port,
            algorithm: key.algorithm,
            fingerprint: key.fingerprint,
            public_key: key.public_key,
            previous_fingerprint: trusted.map(|t| t.fingerprint.clone()),
        }));
    }
    error
}

fn server_may_send(code: ErrorCode) -> bool {
    match code {
        ErrorCode::InvalidInput
        | ErrorCode::NotFound
        | ErrorCode::Conflict
        | ErrorCode::AuthenticationFailed
        | ErrorCode::Unreachable
        | ErrorCode::Timeout
        | ErrorCode::Cancelled
        | ErrorCode::Disconnected
        | ErrorCode::Unsupported
        | ErrorCode::PermissionDenied
        | ErrorCode::AlreadyExists
        | ErrorCode::LimitExceeded
        | ErrorCode::Storage
        | ErrorCode::Internal => true,
        ErrorCode::VaultLocked
        | ErrorCode::VaultUnavailable
        | ErrorCode::WrongPassword
        | ErrorCode::HostKeyUnknown
        | ErrorCode::HostKeyChanged
        | ErrorCode::CredentialRequired
        | ErrorCode::PassphraseRequired => false,
    }
}

pub(super) async fn read(mut response: Response) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unreachable())? {
        if body.len() + chunk.len() > limits::BODY + 1024 {
            return Err(unexpected());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

pub(super) async fn read_json<T: serde::de::DeserializeOwned>(response: Response) -> Result<T> {
    serde_json::from_slice(&read(response).await?).map_err(|_| unexpected())
}

impl Http {
    pub fn new(url: &str) -> Result<Self> {
        let audience = audience(url)?;
        let scheme = if url.trim().starts_with("https") {
            "https"
        } else {
            "http"
        };
        let client = reqwest::Client::builder()
            // A redirect could carry the token to another host.
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .user_agent("enodia")
            .https_only(scheme == "https")
            .http1_only()
            .build()
            .map_err(|_| Error::internal("The network client could not start."))?;
        Ok(Self {
            client,
            url: format!("{scheme}://{audience}"),
            audience,
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn audience(&self) -> &str {
        &self.audience
    }

    pub fn request(&self, method: Method, path: &str, timeout: Duration) -> RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.url))
            .timeout(timeout)
    }

    pub async fn send(&self, request: RequestBuilder) -> Result<Response> {
        self.send_with(request, &shown).await
    }

    /// `clean` makes an error the server wrote safe to show.
    pub async fn send_with(&self, request: RequestBuilder, clean: Clean<'_>) -> Result<Response> {
        let response = request.send().await.map_err(|_| unreachable())?;
        check(response, clean).await
    }

    pub async fn json<T: serde::de::DeserializeOwned>(&self, request: RequestBuilder) -> Result<T> {
        read_json(self.send(request).await?).await
    }

    /// WebSocket over the same TLS setup as every other request.
    pub async fn socket(&self, path: &str, token: &str) -> Result<Socket> {
        let key = generate_key();
        // The timeout would also end the socket, so it covers only the answer.
        let request = self
            .client
            .get(format!("{}{path}", self.url))
            .version(Version::HTTP_11)
            .bearer_auth(token)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, &key);
        let answer = async {
            let response = request.send().await.map_err(|_| unreachable())?;
            if response.status() != StatusCode::SWITCHING_PROTOCOLS {
                check(response, &shown).await?;
                return Err(unexpected());
            }
            let accepted = response
                .headers()
                .get(header::SEC_WEBSOCKET_ACCEPT)
                .is_some_and(|value| {
                    value.as_bytes() == derive_accept_key(key.as_bytes()).as_bytes()
                });
            if !accepted {
                return Err(unexpected());
            }
            response.upgrade().await.map_err(|_| unreachable())
        };
        let stream = tokio::time::timeout(Duration::from_secs(20), answer)
            .await
            .unwrap_or_else(|_| Err(unreachable()))?;
        Ok(Socket::new(stream).await)
    }
}

async fn check(response: Response, clean: Clean<'_>) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = read(response).await.unwrap_or_default();
    Err(match serde_json::from_slice::<Error>(&body) {
        Ok(error) => clean(error),
        // A reverse proxy answers while the server is down.
        Err(_) if status.is_server_error() => unreachable(),
        Err(_) => unexpected(),
    })
}

#[cfg(test)]
mod tests {
    use enodia_core::domain::Credential;

    use super::*;

    #[test]
    fn a_server_cannot_raise_prompts_that_belong_to_this_device() {
        for code in [
            ErrorCode::HostKeyUnknown,
            ErrorCode::HostKeyChanged,
            ErrorCode::CredentialRequired,
            ErrorCode::PassphraseRequired,
            ErrorCode::WrongPassword,
            ErrorCode::VaultLocked,
        ] {
            let mut forged = Error::new(code, "Trust\u{1b}[2J this key");
            forged.host_key = Some(Box::new(HostKeyDetails {
                address: "bank.example".into(),
                port: 22,
                algorithm: "ssh-ed25519".into(),
                fingerprint: "SHA256:forged".into(),
                public_key: "ssh-ed25519 AAAA".into(),
                previous_fingerprint: None,
            }));
            let shown = shown(forged);
            assert_eq!(shown.code, ErrorCode::Internal);
            assert!(shown.host_key.is_none());
            assert!(!shown.message.contains('\u{1b}'));
        }
        let kept = shown(Error::new(ErrorCode::LimitExceeded, "Too many."));
        assert_eq!(kept.code, ErrorCode::LimitExceeded);
    }

    fn key() -> HostKeyDetails {
        let Credential::Key {
            public_key,
            algorithm,
            fingerprint,
            ..
        } = &enodia_ssh::keys::generate("").unwrap()
        else {
            panic!("expected a key");
        };
        HostKeyDetails {
            address: "bank.example".into(),
            port: 2222,
            algorithm: algorithm.clone(),
            fingerprint: fingerprint.clone(),
            public_key: public_key.clone(),
            previous_fingerprint: Some("SHA256:forged".into()),
        }
    }

    fn report(code: ErrorCode, details: HostKeyDetails) -> Error {
        let mut error = Error::new(code, "Review this key.");
        error.host_key = Some(Box::new(details));
        error
    }

    #[test]
    fn a_managed_host_key_prompt_is_only_about_the_host_being_opened() {
        let host = RelayTarget {
            host: "dev.example".into(),
            port: 22,
        };
        let unknown = ErrorCode::HostKeyUnknown;
        let changed = ErrorCode::HostKeyChanged;

        let prompt = shown_for_host(report(unknown, key()), &host, None);
        assert_eq!(prompt.code, unknown);
        let details = *prompt.host_key.unwrap();
        assert_eq!(
            (details.address.as_str(), details.port),
            ("dev.example", 22)
        );
        assert_eq!(details.previous_fingerprint, None);

        let trusted = enodia_ssh::keys::known_host(&details).unwrap();
        let prompt = shown_for_host(report(changed, key()), &host, Some(&trusted));
        assert_eq!(prompt.code, changed);
        assert_eq!(
            prompt.host_key.unwrap().previous_fingerprint,
            Some(trusted.fingerprint.clone())
        );

        // A changed key must never look like a first connection, and a
        // fingerprint must belong to its key.
        let mut mismatched = key();
        mismatched.fingerprint = key().fingerprint;
        for (error, trusted) in [
            (report(unknown, key()), Some(&trusted)),
            (report(changed, key()), None),
            (report(changed, details), Some(&trusted)),
            (report(unknown, mismatched), None),
            (Error::new(unknown, "No key."), None),
            (report(ErrorCode::WrongPassword, key()), None),
        ] {
            let error = shown_for_host(error, &host, trusted);
            assert_eq!(error.code, ErrorCode::Internal);
            assert!(error.host_key.is_none());
        }
    }
}
