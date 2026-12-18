//! Client of the user's own server. Devices sign in with their key; content
//! is encrypted before it gets here.

mod http;
mod socket;

use std::time::{Duration, Instant};

use async_trait::async_trait;
use enodia_core::{Error, ErrorCode, Result, domain::KnownHost};
use enodia_protocol::{
    Device, Envelope,
    api::{
        Bootstrap, Challenge, ChallengeRequest, ManagedRequest, ManagedSession, Page, Push,
        RegisteredDevice, RelayTarget, ServerInfo, Token, TokenRequest,
    },
    from_bytes, sign_challenge, to_bytes,
};
use enodia_sync::{DeviceIdentity, Remote, pairing::Channel};
use reqwest::Method;
use tokio::{io::DuplexStream, sync::Mutex};
use uuid::Uuid;
use zeroize::Zeroizing;

pub(crate) use http::{Http, shown};
pub(crate) use socket::Socket;

const QUICK: Duration = Duration::from_secs(20);
/// Creating a session waits for the host to answer.
const SLOW: Duration = Duration::from_secs(45);
const LONG_POLL: Duration = Duration::from_secs(40);
const MAILBOX_PAUSE: Duration = Duration::from_secs(1);

pub(crate) struct ServerClient {
    http: Http,
    identity: DeviceIdentity,
    token: Mutex<Option<(Zeroizing<String>, Instant)>>,
}

impl ServerClient {
    pub fn new(http: Http, identity: DeviceIdentity) -> Self {
        Self {
            http,
            identity,
            token: Mutex::default(),
        }
    }

    pub fn url(&self) -> &str {
        self.http.url()
    }

    /// Registers this device with the one-use token of a new server.
    pub async fn bootstrap(&self, token: Zeroizing<String>) -> Result<()> {
        let body = Bootstrap {
            token,
            device: self.identity.device(),
        };
        self.http
            .send(
                self.http
                    .request(Method::POST, "/v1/bootstrap", QUICK)
                    .json(&body),
            )
            .await?;
        Ok(())
    }

    async fn token(&self) -> Result<Zeroizing<String>> {
        let mut token = self.token.lock().await;
        if let Some((token, expires)) = &*token
            && *expires > Instant::now()
        {
            return Ok(token.clone());
        }
        let device_id = self.identity.id;
        let request = self
            .http
            .request(Method::POST, "/v1/auth/challenge", QUICK)
            .json(&ChallengeRequest { device_id });
        let Challenge { challenge } = self.http.json(request).await?;
        let signature = sign_challenge(
            &self.identity.signing_key(),
            self.http.audience(),
            device_id,
            &challenge,
        );
        let request = self
            .http
            .request(Method::POST, "/v1/auth/token", QUICK)
            .json(&TokenRequest {
                device_id,
                challenge,
                signature,
            });
        let fresh: Token = self.http.json(request).await?;
        // Renewed early, so it does not expire on the way.
        let life = Duration::from_secs(fresh.expires_in_seconds.min(86_400) * 3 / 4);
        *token = Some((fresh.token.clone(), Instant::now() + life));
        Ok(fresh.token)
    }

    /// Sends a request, signing in again once if the token was dropped, for
    /// example when the server was restored from a backup.
    async fn call(
        &self,
        method: Method,
        path: &str,
        timeout: Duration,
        body: impl Fn(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response> {
        self.call_with(method, path, timeout, body, &shown).await
    }

    async fn call_with(
        &self,
        method: Method,
        path: &str,
        timeout: Duration,
        body: impl Fn(reqwest::RequestBuilder) -> reqwest::RequestBuilder,
        clean: http::Clean<'_>,
    ) -> Result<reqwest::Response> {
        let mut retried = false;
        loop {
            let token = self.token().await?;
            let request = self.http.request(method.clone(), path, timeout);
            let request = body(request.bearer_auth(token.as_str()));
            match self.http.send_with(request, clean).await {
                Err(error) if error.code == ErrorCode::AuthenticationFailed && !retried => {
                    retried = true;
                    *self.token.lock().await = None;
                }
                result => return result,
            }
        }
    }

    async fn get<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        http::read_json(self.call(Method::GET, path, QUICK, |r| r).await?).await
    }

    pub async fn info(&self) -> Result<ServerInfo> {
        self.get("/v1/info").await
    }

    pub async fn devices(&self) -> Result<Vec<RegisteredDevice>> {
        self.get("/v1/devices").await
    }

    pub async fn add_device(&self, device: &Device) -> Result<()> {
        self.call(Method::POST, "/v1/devices", QUICK, |r| r.json(device))
            .await?;
        Ok(())
    }

    pub async fn revoke(&self, device: Uuid) -> Result<()> {
        let path = format!("/v1/devices/{device}/revoke");
        self.call(Method::POST, &path, QUICK, |r| r).await?;
        Ok(())
    }

    /// Waits until the log moves past `cursor` or for a while.
    pub async fn changed(&self, cursor: u64) -> Result<()> {
        let path = format!("/v1/sync/events?cursor={cursor}");
        self.call(Method::GET, &path, LONG_POLL, |r| r).await?;
        Ok(())
    }

    pub async fn open_mailbox(&self, id: &str) -> Result<()> {
        self.call(Method::POST, &format!("/v1/pairing/{id}"), QUICK, |r| r)
            .await?;
        Ok(())
    }

    pub async fn close_mailbox(&self, id: &str) -> Result<()> {
        self.call(Method::DELETE, &format!("/v1/pairing/{id}"), QUICK, |r| r)
            .await?;
        Ok(())
    }

    pub fn mailbox(&self, id: String) -> Mailbox {
        Mailbox::new(self.http.clone(), id, true)
    }

    async fn socket(&self, path: &str) -> Result<Socket> {
        let token = self.token().await?;
        self.http.socket(path, &token).await
    }

    /// A byte stream to `host`, opened by the server. It carries SSH, which
    /// the server can neither read nor change unnoticed.
    pub async fn relay(&self, host: &str, port: u16) -> Result<DuplexStream> {
        let mut socket = self.socket("/v1/relay").await?;
        let target = RelayTarget {
            host: host.to_owned(),
            port,
        };
        socket.send_json(&target).await?;
        match socket.receive_json::<Option<Error>>().await? {
            None => Ok(socket.into_stream()),
            Some(error) => Err(shown(error)),
        }
    }

    pub async fn managed_sessions(&self) -> Result<Vec<ManagedSession>> {
        self.get("/v1/sessions").await
    }

    /// `trusted` is what this device knows about the host.
    pub async fn create_managed(
        &self,
        request: &ManagedRequest,
        trusted: Option<&KnownHost>,
    ) -> Result<()> {
        let clean = |error| http::shown_for_host(error, &request.target, trusted);
        let body = |r: reqwest::RequestBuilder| r.json(request);
        self.call_with(Method::POST, "/v1/sessions", SLOW, body, &clean)
            .await?;
        Ok(())
    }

    pub async fn close_managed(&self, id: Uuid) -> Result<()> {
        self.call(Method::DELETE, &format!("/v1/sessions/{id}"), QUICK, |r| r)
            .await?;
        Ok(())
    }

    pub async fn attach_managed(&self, id: Uuid) -> Result<Socket> {
        self.socket(&format!("/v1/sessions/{id}")).await
    }
}

#[async_trait]
impl Remote for ServerClient {
    async fn pull(&self, cursor: u64) -> Result<Page> {
        let path = format!("/v1/sync/pull?cursor={cursor}");
        let response = self.call(Method::GET, &path, SLOW, |r| r).await?;
        from_bytes(&http::read(response).await?)
    }

    async fn push(&self, envelopes: Vec<Envelope>) -> Result<()> {
        let body = to_bytes(&Push { envelopes })?;
        self.call(Method::POST, "/v1/sync/push", SLOW, |r| {
            r.body(body.clone())
        })
        .await?;
        Ok(())
    }
}

/// Pairing messages through the server, which sees only ciphertext.
pub(crate) struct Mailbox {
    http: Http,
    id: String,
    host: bool,
    received: usize,
}

impl Mailbox {
    pub fn new(http: Http, id: String, host: bool) -> Self {
        Self {
            http,
            id,
            host,
            received: 0,
        }
    }

    fn path(&self, host: bool) -> String {
        let side = if host { "host" } else { "guest" };
        format!("/v1/pairing/{}/{side}", self.id)
    }
}

#[async_trait]
impl Channel for Mailbox {
    async fn send(&mut self, message: Vec<u8>) -> Result<()> {
        let request = self
            .http
            .request(Method::POST, &self.path(self.host), QUICK)
            .body(message);
        self.http.send(request).await?;
        Ok(())
    }

    /// Waits as long as the mailbox exists. Callers set the overall limit.
    async fn receive(&mut self) -> Result<Vec<u8>> {
        let path = format!("{}?index={}", self.path(!self.host), self.received);
        loop {
            let request = self.http.request(Method::GET, &path, LONG_POLL);
            let response = self.http.send(request).await?;
            if response.status() == reqwest::StatusCode::NO_CONTENT {
                // The server should hold the request; one that answers at
                // once must not make this a busy loop.
                tokio::time::sleep(MAILBOX_PAUSE).await;
                continue;
            }
            let message = http::read(response).await?;
            self.received += 1;
            return Ok(message);
        }
    }
}
