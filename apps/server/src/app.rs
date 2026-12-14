use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, Request, State,
        rejection::JsonRejection,
    },
    http::{StatusCode, header, request::Parts},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{Device, api, from_bytes, limits as wire, to_bytes, verify_challenge};
use serde::Deserialize;
use tokio::sync::{Semaphore, broadcast};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    config::Config,
    limits::{self, RateLimits},
    managed::{self, ManagedSessions},
    pairing::{MESSAGE, Mailboxes, Side},
    relay,
    store::{ServerStore, TOKEN_LIFE},
};

const RECHECK: Duration = Duration::from_secs(15);
const CHALLENGES: usize = 1024;
const CHALLENGE_LIFE: Duration = Duration::from_secs(60);

pub struct App {
    pub config: Config,
    pub store: ServerStore,
    pub(crate) rates: RateLimits,
    mailboxes: Mailboxes,
    challenges: Mutex<HashMap<[u8; 32], (Uuid, Instant)>>,
    requests: Semaphore,
    /// Devices revoked while connected, so that open channels end now.
    pub(crate) revoked: broadcast::Sender<Uuid>,
    /// The server is stopping; open channels end too.
    pub(crate) closing: CancellationToken,
    pub(crate) relays: relay::Relays,
    pub(crate) managed: ManagedSessions,
}

pub type Shared = State<Arc<App>>;

/// An error as JSON, with its HTTP status.
pub struct Failure(pub Error);

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

impl From<JsonRejection> for Failure {
    fn from(_: JsonRejection) -> Self {
        // The detail could repeat part of the request.
        Self(Error::invalid("The message could not be read."))
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status = match self.0.code {
            ErrorCode::InvalidInput => StatusCode::BAD_REQUEST,
            ErrorCode::AuthenticationFailed => StatusCode::UNAUTHORIZED,
            ErrorCode::PermissionDenied => StatusCode::FORBIDDEN,
            ErrorCode::NotFound => StatusCode::NOT_FOUND,
            ErrorCode::Conflict | ErrorCode::AlreadyExists => StatusCode::CONFLICT,
            ErrorCode::LimitExceeded if self.0.retryable => StatusCode::TOO_MANY_REQUESTS,
            ErrorCode::LimitExceeded => StatusCode::INSUFFICIENT_STORAGE,
            ErrorCode::Storage | ErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, Json(self.0)).into_response()
    }
}

pub type Answer<T> = std::result::Result<T, Failure>;

fn unauthorized() -> Error {
    Error::new(
        ErrorCode::AuthenticationFailed,
        "This device is not signed in or was revoked.",
    )
}

/// The device behind a valid bearer token. Tokens are only read from the
/// header: a query string would end up in logs.
pub struct SignedIn(pub Uuid);

impl FromRequestParts<Arc<App>> for SignedIn {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Answer<Self> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        let device = match token {
            Some(token) => app.store.token_device(token).await?,
            None => None,
        };
        let Some(device) = device else {
            // Guessing tokens is as limited as guessing anything else.
            app.rates.anonymous(client_ip(parts, app))?;
            return Err(unauthorized().into());
        };
        app.rates.device(device)?;
        Ok(Self(device))
    }
}

/// A request without a token, within the budget of its address.
struct Anonymous;

impl FromRequestParts<Arc<App>> for Anonymous {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, app: &Arc<App>) -> Answer<Self> {
        app.rates.anonymous(client_ip(parts, app))?;
        Ok(Self)
    }
}

fn client_ip(parts: &Parts, app: &App) -> IpAddr {
    let direct = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::from([0, 0, 0, 0]), |info| info.0.ip());
    if !app.config.behind_proxy {
        return direct;
    }
    // Only the last entry was written by the proxy; clients can send others.
    parts
        .headers
        .get_all("x-forwarded-for")
        .iter()
        .next_back()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.rsplit(',').next())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(direct)
}

impl App {
    pub async fn new(config: Config) -> Result<Arc<Self>> {
        let store = ServerStore::open(&config.data).await?;
        if store.devices().await?.is_empty() && store.setup_token().is_none() {
            store.create_setup_token()?;
        }
        let app = Arc::new(Self {
            managed: ManagedSessions::default(),
            relays: relay::Relays::default(),
            rates: RateLimits::default(),
            mailboxes: Mailboxes::default(),
            challenges: Mutex::default(),
            requests: Semaphore::new(limits::CONCURRENT),
            revoked: broadcast::channel(64).0,
            closing: CancellationToken::new(),
            config,
            store,
        });
        managed::spawn_cleanup(&app);
        Ok(app)
    }

    pub async fn revoke(&self, device: Uuid) -> Result<()> {
        self.store.revoke(device).await?;
        // Having no open channel is fine.
        let _ = self.revoked.send(device);
        Ok(())
    }

    /// Resolves when a channel of this device must end.
    pub(crate) async fn until_closed(&self, device: Uuid) {
        tokio::select! {
            () = self.closing.cancelled() => {}
            () = self.until_revoked(device) => {}
        }
    }

    /// Resolves when the device loses access. Subscribed before the check, so
    /// a revocation in between is not missed. Checked again now and then, for
    /// devices revoked with the command line.
    async fn until_revoked(&self, device: Uuid) {
        let mut events = self.revoked.subscribe();
        loop {
            if !matches!(self.store.active_device(device).await, Ok(Some(_))) {
                return;
            }
            loop {
                match tokio::time::timeout(RECHECK, events.recv()).await {
                    Ok(Ok(id)) if id == device => return,
                    Ok(Ok(_)) => {}
                    Err(_) | Ok(Err(broadcast::error::RecvError::Lagged(_))) => break,
                    Ok(Err(broadcast::error::RecvError::Closed)) => return,
                }
            }
        }
    }

    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .route("/healthz", get(|| async { "ok" }))
            .route("/readyz", get(ready))
            .route("/v1/info", get(info))
            .route("/v1/bootstrap", post(bootstrap))
            .route("/v1/auth/challenge", post(challenge))
            .route("/v1/auth/token", post(token))
            .route("/v1/devices", get(devices).post(add_device))
            .route("/v1/devices/{id}/revoke", post(revoke))
            .route("/v1/pairing/{id}", post(open_pairing).delete(close_pairing))
            .route("/v1/pairing/{id}/{side}", get(receive).post(send))
            .route("/v1/sync/pull", get(pull))
            .route("/v1/sync/push", post(push))
            .route("/v1/sync/events", get(events))
            .route("/v1/relay", get(relay::open))
            .route("/v1/sessions", get(managed::list).post(managed::create))
            .route(
                "/v1/sessions/{id}",
                delete(managed::close).get(managed::attach),
            )
            .layer(DefaultBodyLimit::max(wire::BODY + 1024))
            .layer(middleware::from_fn_with_state(self.clone(), bounded))
            .with_state(self.clone())
    }
}

/// Limits how many requests run at once and for how long.
async fn bounded(State(app): Shared, request: Request, next: Next) -> Response {
    let Ok(_permit) = app.requests.try_acquire() else {
        return Failure(Error {
            retryable: true,
            ..Error::new(ErrorCode::LimitExceeded, "The server is busy.")
        })
        .into_response();
    };
    tokio::time::timeout(limits::REQUEST, next.run(request))
        .await
        .unwrap_or_else(|_| {
            Failure(Error::new(ErrorCode::Timeout, "The request took too long.")).into_response()
        })
}

async fn ready(State(app): Shared) -> Response {
    if app.store.ready().await {
        "ok".into_response()
    } else {
        StatusCode::SERVICE_UNAVAILABLE.into_response()
    }
}

async fn info(State(app): Shared, _: SignedIn) -> Json<api::ServerInfo> {
    Json(api::ServerInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        relay: app.config.relay,
        managed_sessions: app.config.managed_sessions,
    })
}

async fn bootstrap(
    State(app): Shared,
    _: Anonymous,
    body: std::result::Result<Json<api::Bootstrap>, JsonRejection>,
) -> Answer<StatusCode> {
    let Json(request) = body?;
    app.store.bootstrap(&request.token, &request.device).await?;
    tracing::info!(device = %request.device.id, "first device registered");
    Ok(StatusCode::NO_CONTENT)
}

async fn challenge(
    State(app): Shared,
    _: Anonymous,
    body: std::result::Result<Json<api::ChallengeRequest>, JsonRejection>,
) -> Answer<Json<api::Challenge>> {
    let Json(request) = body?;
    let mut challenge = [0; 32];
    getrandom::fill(&mut challenge)
        .map_err(|_| Error::internal("The system random generator is unavailable."))?;
    let now = Instant::now();
    let mut pending = app
        .challenges
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    pending.retain(|_, (_, expires)| *expires > now);
    if pending.len() >= CHALLENGES {
        return Err(Error {
            retryable: true,
            ..Error::new(ErrorCode::LimitExceeded, "The server is busy.")
        }
        .into());
    }
    // Unknown devices get one too, so the answer does not tell who exists.
    pending.insert(challenge, (request.device_id, now + CHALLENGE_LIFE));
    Ok(Json(api::Challenge { challenge }))
}

async fn token(
    State(app): Shared,
    _: Anonymous,
    body: std::result::Result<Json<api::TokenRequest>, JsonRejection>,
) -> Answer<Json<api::Token>> {
    let Json(request) = body?;
    let pending = app
        .challenges
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&request.challenge);
    let expected = pending
        .is_some_and(|(device, expires)| device == request.device_id && expires > Instant::now());
    let device = app.store.active_device(request.device_id).await?;
    let valid = expected
        && device.is_some_and(|device| {
            verify_challenge(
                &device.signing,
                &app.config.audience,
                device.id,
                &request.challenge,
                &request.signature,
            )
        });
    if !valid {
        return Err(unauthorized().into());
    }
    Ok(Json(api::Token {
        token: app.store.issue_token(request.device_id).await?,
        expires_in_seconds: TOKEN_LIFE.as_secs(),
    }))
}

async fn devices(State(app): Shared, _: SignedIn) -> Answer<Json<Vec<api::RegisteredDevice>>> {
    Ok(Json(app.store.devices().await?))
}

async fn add_device(
    State(app): Shared,
    SignedIn(by): SignedIn,
    body: std::result::Result<Json<Device>, JsonRejection>,
) -> Answer<StatusCode> {
    let Json(device) = body?;
    app.store.add_device(&device).await?;
    tracing::info!(device = %device.id, %by, "device registered");
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke(
    State(app): Shared,
    SignedIn(by): SignedIn,
    Path(id): Path<Uuid>,
) -> Answer<StatusCode> {
    app.revoke(id).await?;
    tracing::info!(device = %id, %by, "device revoked");
    Ok(StatusCode::NO_CONTENT)
}

async fn open_pairing(
    State(app): Shared,
    _: SignedIn,
    Path(id): Path<String>,
) -> Answer<StatusCode> {
    app.mailboxes.open(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn close_pairing(State(app): Shared, _: SignedIn, Path(id): Path<String>) -> StatusCode {
    app.mailboxes.close(&id);
    StatusCode::NO_CONTENT
}

fn side(name: &str) -> Result<Side> {
    match name {
        "host" => Ok(Side::Host),
        "guest" => Ok(Side::Guest),
        _ => Err(Error::not_found("Page")),
    }
}

async fn send(
    State(app): Shared,
    _: Anonymous,
    Path((id, from)): Path<(String, String)>,
    body: Bytes,
) -> Answer<StatusCode> {
    if body.len() > MESSAGE {
        return Err(Error::invalid("The message could not be read.").into());
    }
    app.mailboxes.send(&id, side(&from)?, body.to_vec())?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct Index {
    index: usize,
}

async fn receive(
    State(app): Shared,
    _: Anonymous,
    Path((id, from)): Path<(String, String)>,
    Query(Index { index }): Query<Index>,
) -> Answer<Response> {
    let message = app
        .mailboxes
        .receive(&id, side(&from)?, index, limits::LONG_POLL)
        .await?;
    Ok(message.map_or_else(|| StatusCode::NO_CONTENT.into_response(), binary))
}

fn binary(bytes: Vec<u8>) -> Response {
    ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response()
}

#[derive(Deserialize)]
struct Cursor {
    cursor: u64,
}

async fn pull(
    State(app): Shared,
    _: SignedIn,
    Query(Cursor { cursor }): Query<Cursor>,
) -> Answer<Response> {
    Ok(binary(to_bytes(&app.store.pull(cursor).await?)?))
}

async fn push(State(app): Shared, _: SignedIn, body: Bytes) -> Answer<StatusCode> {
    let push: api::Push = from_bytes(&body)?;
    app.store
        .push(&push.envelopes, app.config.storage_quota)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Long poll: answers when the log moves past `cursor`, or with the same
/// position after a while.
async fn events(
    State(app): Shared,
    SignedIn(device): SignedIn,
    Query(Cursor { cursor }): Query<Cursor>,
) -> Answer<Json<u64>> {
    let mut head = app.store.watch_head();
    tokio::select! {
        _ = head.wait_for(|head| *head != cursor) => {}
        () = tokio::time::sleep(limits::LONG_POLL) => {}
        () = app.until_closed(device) => return Err(unauthorized().into()),
    }
    let current = *head.borrow();
    Ok(Json(current))
}
