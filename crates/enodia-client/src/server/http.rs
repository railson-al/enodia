use std::time::Duration;

use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{api::audience, limits};
use reqwest::{Method, RequestBuilder, Response, StatusCode, Version, header, redirect};
use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};

use super::Socket;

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

/// The message was written by the server: bound it before showing it.
pub(super) fn shown(mut error: Error) -> Error {
    error.message = error
        .message
        .chars()
        .filter(|c| !c.is_control())
        .take(300)
        .collect();
    error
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
        let response = request.send().await.map_err(|_| unreachable())?;
        check(response).await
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
                check(response).await?;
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

async fn check(response: Response) -> Result<Response> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = read(response).await.unwrap_or_default();
    Err(match serde_json::from_slice::<Error>(&body) {
        Ok(error) => shown(error),
        // A reverse proxy answers while the server is down.
        Err(_) if status.is_server_error() => unreachable(),
        Err(_) => unexpected(),
    })
}
