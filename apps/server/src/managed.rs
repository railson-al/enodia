//! Sessions whose SSH connection ends on this server, so they outlive the
//! desktop. The server sees their content; they are off by default (ADR-005).

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, PoisonError, RwLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use axum::{
    Json,
    extract::{
        Path, State, WebSocketUpgrade,
        rejection::JsonRejection,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::Response,
};
use enodia_core::{Error, ErrorCode, Result, ports::TerminalTransport};
use enodia_protocol::api::{
    ManagedControl, ManagedCredential, ManagedRequest, ManagedSession, RelayTarget,
};
use enodia_session::{
    Connector, Frame, Progress, ReconnectPolicy, Session, SessionConfig, SessionState, Size,
};
use enodia_ssh::{Auth, ConnectOptions, SshConnection, Target};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    app::{Answer, App, Shared, SignedIn},
    relay::{PING, SILENCE, send_json},
};

const MAX_SESSIONS: usize = 50;
const MAX_VIEWS: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// An ended session stays this long, so its last output can be read.
const ENDED_LIFE: Duration = Duration::from_secs(300);
const FIRST_MESSAGE: Duration = Duration::from_secs(10);

struct Entry {
    id: Uuid,
    session: Session,
    title: String,
    target: RelayTarget,
    username: String,
    views: Mutex<Views>,
    /// The view that types and resizes.
    controller: watch::Sender<Option<Uuid>>,
}

struct Views {
    count: usize,
    idle_since: Instant,
}

impl Entry {
    fn ended(&self) -> bool {
        matches!(
            self.session.state(),
            SessionState::Disconnected { .. } | SessionState::Closed
        )
    }

    fn info(&self, ttl: Duration) -> ManagedSession {
        let views = self.views.lock().unwrap_or_else(PoisonError::into_inner);
        ManagedSession {
            id: self.id,
            title: self.title.clone(),
            target: self.target.clone(),
            username: self.username.clone(),
            attached: views.count,
            expires_in_seconds: (views.count == 0)
                .then(|| ttl.saturating_sub(views.idle_since.elapsed()).as_secs()),
        }
    }

    fn expired(&self, ttl: Duration) -> bool {
        let views = self.views.lock().unwrap_or_else(PoisonError::into_inner);
        let life = if self.ended() {
            ENDED_LIFE.min(ttl)
        } else {
            ttl
        };
        views.count == 0 && views.idle_since.elapsed() >= life
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.session.close();
    }
}

#[derive(Default)]
pub struct ManagedSessions(RwLock<HashMap<Uuid, Arc<Entry>>>);

impl ManagedSessions {
    fn get(&self, id: Uuid) -> Result<Arc<Entry>> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned()
            .ok_or_else(|| Error::not_found("Session"))
    }

    fn remove(&self, id: Uuid) -> Option<Arc<Entry>> {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id)
    }

    fn expire(&self, ttl: Duration) {
        self.0
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|_, entry| {
                let keep = !entry.expired(ttl);
                if !keep {
                    entry.session.close();
                }
                keep
            });
    }
}

pub(crate) fn spawn_cleanup(app: &Arc<App>) {
    let app: Weak<App> = Arc::downgrade(app);
    tokio::spawn(async move {
        loop {
            let Some(strong) = app.upgrade() else { return };
            let ttl = strong.config.session_ttl;
            strong.managed.expire(ttl);
            drop(strong);
            tokio::time::sleep((ttl / 4).min(Duration::from_secs(30))).await;
        }
    });
}

/// Connects once. The credential is taken out on use and then wiped.
struct HostConnector {
    app: Weak<App>,
    target: RelayTarget,
    username: String,
    trusted_key: Option<String>,
    credential: Mutex<Option<ManagedCredential>>,
    used: AtomicBool,
}

#[async_trait]
impl Connector for HostConnector {
    async fn connect(
        &self,
        size: Size,
        _: Progress,
        cancel: CancellationToken,
    ) -> Result<TerminalTransport> {
        if self.used.swap(true, Ordering::Relaxed) {
            return Err(Error::new(
                ErrorCode::Disconnected,
                "The session has ended.",
            ));
        }
        let credential = self
            .credential
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let app = self.app.upgrade().ok_or_else(Error::cancelled)?;
        let stream = app
            .config
            .destinations
            .connect(&self.target.host, self.target.port)
            .await?;
        drop(app);
        let auth = match credential {
            None => Auth::Missing,
            Some(ManagedCredential::Password { password }) => Auth::Password(password),
            Some(ManagedCredential::Key {
                private_key,
                passphrase,
            }) => Auth::Key {
                private_key,
                passphrase,
            },
        };
        let options = ConnectOptions {
            target: Target {
                address: self.target.host.clone(),
                port: self.target.port,
                username: self.username.clone(),
            },
            trusted_key: self.trusted_key.clone(),
            auth,
            timeout: CONNECT_TIMEOUT,
            cancel,
            on_stage: Box::new(|_| {}),
        };
        SshConnection::connect_over(stream, options)
            .await?
            .open_shell(size.cols, size.rows, None)
            .await
    }
}

fn enabled(app: &App) -> Result<()> {
    if app.config.managed_sessions {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::Unsupported,
            "Managed sessions are turned off on this server.",
        ))
    }
}

pub async fn list(State(app): Shared, _: SignedIn) -> Answer<Json<Vec<ManagedSession>>> {
    enabled(&app)?;
    let sessions = app.managed.0.read().unwrap_or_else(PoisonError::into_inner);
    let ttl = app.config.session_ttl;
    Ok(Json(
        sessions
            .values()
            .filter(|entry| !entry.ended())
            .map(|entry| entry.info(ttl))
            .collect(),
    ))
}

/// Answers once the shell is open, or with the reason it is not.
pub async fn create(
    State(app): Shared,
    SignedIn(device): SignedIn,
    body: std::result::Result<Json<ManagedRequest>, JsonRejection>,
) -> Answer<Json<ManagedSession>> {
    enabled(&app)?;
    let Json(request) = body?;
    if request.title.len() > 200 || request.username.is_empty() || request.username.len() > 200 {
        return Err(Error::invalid("The session request is not valid.").into());
    }
    let size = Size {
        cols: request.cols.max(1),
        rows: request.rows.max(1),
    };
    let connector = Arc::new(HostConnector {
        app: Arc::downgrade(&app),
        target: request.target.clone(),
        username: request.username.clone(),
        trusted_key: request.trusted_key,
        credential: Mutex::new(request.credential),
        used: AtomicBool::new(false),
    });
    let entry = {
        let mut sessions = app
            .managed
            .0
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if sessions.len() >= MAX_SESSIONS {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This server has too many managed sessions. Close some first.",
            )
            .into());
        }
        if sessions.contains_key(&request.id) {
            return Err(
                Error::new(ErrorCode::AlreadyExists, "This session already exists.").into(),
            );
        }
        let entry = Arc::new(Entry {
            id: request.id,
            session: Session::spawn(
                connector,
                SessionConfig {
                    reconnect: ReconnectPolicy {
                        max_attempts: 0,
                        ..ReconnectPolicy::default()
                    },
                    ..SessionConfig::new(size)
                },
            ),
            title: request.title,
            target: request.target,
            username: request.username,
            views: Mutex::new(Views {
                count: 0,
                idle_since: Instant::now(),
            }),
            controller: watch::Sender::new(None),
        });
        sessions.insert(entry.id, entry.clone());
        entry
    };
    // If the device gives up waiting, nothing stays behind.
    let mut pending = Pending {
        app: &app,
        id: Some(entry.id),
    };
    let mut states = entry.session.watch();
    let state = states
        .wait_for(|state| {
            matches!(
                state,
                SessionState::Connected | SessionState::Disconnected { .. } | SessionState::Closed
            )
        })
        .await
        .map(|state| state.clone())
        .unwrap_or(SessionState::Closed);
    if let SessionState::Disconnected {
        error: Some(error), ..
    } = state
    {
        return Err(error.into());
    }
    pending.id = None;
    tracing::info!(session = %entry.id, %device, "managed session opened");
    Ok(Json(entry.info(app.config.session_ttl)))
}

struct Pending<'a> {
    app: &'a App,
    id: Option<Uuid>,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if let Some(entry) = self.id.and_then(|id| self.app.managed.remove(id)) {
            entry.session.close();
        }
    }
}

pub async fn close(State(app): Shared, _: SignedIn, Path(id): Path<Uuid>) -> Answer<StatusCode> {
    enabled(&app)?;
    let entry = app
        .managed
        .remove(id)
        .ok_or_else(|| Error::not_found("Session"))?;
    entry.session.close();
    Ok(StatusCode::NO_CONTENT)
}

pub async fn attach(
    State(app): Shared,
    SignedIn(device): SignedIn,
    Path(id): Path<Uuid>,
    upgrade: WebSocketUpgrade,
) -> Answer<Response> {
    enabled(&app)?;
    let view = View::new(app.managed.get(id)?)?;
    Ok(upgrade
        .max_message_size(64 * 1024)
        .max_frame_size(64 * 1024)
        .on_upgrade(move |socket| async move {
            tokio::select! {
                () = view.run(socket) => {}
                () = app.until_closed(device) => {}
            }
        }))
}

/// One attached device.
struct View {
    id: Uuid,
    entry: Arc<Entry>,
}

impl View {
    fn new(entry: Arc<Entry>) -> Result<Self> {
        let mut views = entry.views.lock().unwrap_or_else(PoisonError::into_inner);
        if views.count >= MAX_VIEWS {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many devices are attached to this session.",
            ));
        }
        views.count += 1;
        drop(views);
        Ok(Self {
            id: Uuid::new_v4(),
            entry,
        })
    }

    fn controls(&self) -> bool {
        *self.entry.controller.borrow() == Some(self.id)
    }

    async fn run(&self, mut socket: WebSocket) {
        let first = tokio::time::timeout(FIRST_MESSAGE, socket.recv()).await;
        let Ok(Some(Ok(Message::Text(text)))) = first else {
            return;
        };
        let Ok(ManagedControl::Attach { cursor, cols, rows }) = serde_json::from_str(&text) else {
            return;
        };
        let session = &self.entry.session;
        self.entry.controller.send_if_modified(|controller| {
            let free = controller.is_none();
            if free {
                *controller = Some(self.id);
            }
            free
        });
        if self.controls() {
            let _ = session.resize(Size { cols, rows });
        }
        // Unpaced: a device with a bad network must not stall the others. It
        // sees a gap instead.
        let mut output = session.subscribe(cursor, false);
        let mut states = session.watch();
        let mut controller = self.entry.controller.subscribe();
        controller.mark_changed();
        let mut ping = tokio::time::interval(PING);
        let mut heard = tokio::time::Instant::now();
        loop {
            tokio::select! {
                // Output goes before the end of the session.
                biased;
                _ = ping.tick() => {
                    if heard.elapsed() > SILENCE
                        || socket.send(Message::Ping(Vec::new().into())).await.is_err()
                    {
                        return;
                    }
                }
                message = socket.recv() => {
                    heard = tokio::time::Instant::now();
                    let Some(Ok(message)) = message else { return };
                    if !self.input(message).await {
                        return;
                    }
                }
                changed = controller.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let is_you = self.controls();
                    controller.mark_unchanged();
                    if !send_json(&mut socket, &ManagedControl::Controller { is_you }).await {
                        return;
                    }
                }
                frame = output.next() => {
                    let Some(frame) = frame else {
                        ended(&mut socket, None, None).await;
                        return;
                    };
                    if socket.send(Message::Binary(encode(&frame).into())).await.is_err() {
                        return;
                    }
                }
                (exit_code, error) = exit(&mut states) => {
                    ended(&mut socket, exit_code, error).await;
                    return;
                }
            }
        }
    }

    /// Returns whether to keep the connection.
    async fn input(&self, message: Message) -> bool {
        let session = &self.entry.session;
        match message {
            // Input from observers is dropped; their screen says so.
            Message::Binary(data) if self.controls() => session.write(data).await.is_ok(),
            Message::Binary(_) | Message::Ping(_) | Message::Pong(_) => true,
            Message::Text(text) => {
                match serde_json::from_str(&text) {
                    Ok(ManagedControl::TakeControl) => {
                        self.entry.controller.send_replace(Some(self.id));
                    }
                    Ok(ManagedControl::Resize { cols, rows }) if self.controls() => {
                        let _ = session.resize(Size { cols, rows });
                    }
                    Ok(ManagedControl::Resize { .. }) => {}
                    _ => return false,
                }
                true
            }
            Message::Close(_) => false,
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let mut views = self
            .entry
            .views
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        views.count -= 1;
        views.idle_since = Instant::now();
        drop(views);
        self.entry.controller.send_if_modified(|controller| {
            let mine = *controller == Some(self.id);
            if mine {
                *controller = None;
            }
            mine
        });
    }
}

/// Resolves when the shell ended, with how it did.
async fn exit(states: &mut watch::Receiver<SessionState>) -> (Option<u32>, Option<Error>) {
    let ended = |state: &SessionState| matches!(state, SessionState::Disconnected { .. });
    match states.wait_for(ended).await.as_deref() {
        Ok(SessionState::Disconnected { exit_code, error }) => (*exit_code, error.clone()),
        _ => (None, None),
    }
}

async fn ended(socket: &mut WebSocket, exit_code: Option<u32>, error: Option<Error>) {
    send_json(socket, &ManagedControl::Ended { exit_code, error }).await;
    let _ = socket.send(Message::Close(None)).await;
}

/// `cursor: u64 LE | gap: u8 | data`
fn encode(frame: &Frame) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(9 + frame.data.len());
    bytes.extend_from_slice(&frame.cursor.to_le_bytes());
    bytes.push(u8::from(frame.gap));
    bytes.extend_from_slice(&frame.data);
    bytes
}
