//! Sessions that live on the user's server (ADR-005). The server ends SSH and
//! sees the terminal, so this only runs for hosts set to that mode.

use std::{
    sync::{
        Arc, Mutex, PoisonError, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use enodia_core::{
    Error, ErrorCode, Result,
    domain::Credential,
    ports::{TRANSPORT_QUEUE, TerminalTransport, TransportEvent, TransportInput},
};
use enodia_protocol::api::{
    ManagedControl, ManagedCredential, ManagedRequest, ManagedSession, RelayTarget,
};
use enodia_session::{Connector, Progress, SessionState, Size};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::{mpsc, watch};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Client, ClientEvent, Inner,
    server::{Socket, shown},
};

const SILENCE: Duration = Duration::from_secs(90);

pub(crate) struct ManagedConnector {
    pub client: Weak<Inner>,
    pub host_id: Uuid,
    /// Name of the session on the server, chosen here.
    pub id: Uuid,
    /// Set once it should exist, so that attaching to a lost session is
    /// reported instead of silently starting over.
    pub created: AtomicBool,
    pub password: Mutex<Option<Zeroizing<String>>>,
    /// Output already shown, where the next attachment continues.
    cursor: Arc<AtomicU64>,
    /// Whether this device types, or only watches.
    controls: watch::Sender<bool>,
    take_control: Mutex<Option<mpsc::Sender<ManagedControl>>>,
}

impl ManagedConnector {
    pub fn new(client: Weak<Inner>, host_id: Uuid, id: Uuid, created: bool) -> Self {
        Self {
            client,
            host_id,
            id,
            created: AtomicBool::new(created),
            password: Mutex::default(),
            cursor: Arc::default(),
            controls: watch::Sender::new(true),
            take_control: Mutex::default(),
        }
    }

    pub fn controls(&self) -> bool {
        *self.controls.borrow()
    }

    pub fn take_control(&self) {
        let sender = self
            .take_control
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(sender) = &*sender {
            // A full queue already holds a request.
            let _ = sender.try_send(ManagedControl::TakeControl);
        }
    }

    async fn create(&self, client: &Client, size: Size) -> Result<()> {
        let host = client.host(self.host_id).await?;
        let trusted = client
            .library()
            .known_host(&host.address, host.port)
            .await?;
        let typed = self
            .password
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        // The credential leaves this device only after the user trusts the
        // host, and only for this request.
        let credential = match (&trusted, typed, host.identity_id) {
            (None, ..) => None,
            (_, Some(password), _) => Some(ManagedCredential::Password { password }),
            (_, None, None) => {
                return Err(Error::new(
                    ErrorCode::CredentialRequired,
                    "Enter the password for this host.",
                ));
            }
            (_, None, Some(id)) => Some(match &client.library().identity(id).await?.credential {
                Credential::Password { password } => ManagedCredential::Password {
                    password: Zeroizing::new(password.clone()),
                },
                Credential::Key {
                    private_key,
                    passphrase,
                    ..
                } => ManagedCredential::Key {
                    private_key: Zeroizing::new(private_key.clone()),
                    passphrase: passphrase.clone().map(Zeroizing::new),
                },
            }),
        };
        let request = ManagedRequest {
            id: self.id,
            title: host.name,
            target: RelayTarget {
                host: host.address,
                port: host.port,
            },
            username: host.username,
            trusted_key: trusted.as_ref().map(|known| known.public_key.clone()),
            credential,
            cols: size.cols,
            rows: size.rows,
        };
        client
            .server()
            .await?
            .create_managed(&request, trusted.as_ref())
            .await?;
        self.created.store(true, Ordering::Relaxed);
        Ok(())
    }
}

#[async_trait]
impl Connector for ManagedConnector {
    async fn connect(
        &self,
        size: Size,
        progress: Progress,
        cancel: CancellationToken,
    ) -> Result<TerminalTransport> {
        let inner = self.client.upgrade().ok_or_else(Error::cancelled)?;
        let client = Client { inner };
        progress.report(SessionState::Connecting);
        let attach = async {
            if !self.created.load(Ordering::Relaxed) {
                self.create(&client, size).await?;
            }
            let mut socket = client.server().await?.attach_managed(self.id).await?;
            let cursor = match self.cursor.load(Ordering::Relaxed) {
                0 => None,
                cursor => Some(cursor),
            };
            let Size { cols, rows } = size;
            socket
                .send_json(&ManagedControl::Attach { cursor, cols, rows })
                .await?;
            Ok(socket)
        };
        let socket = tokio::select! {
            () = cancel.cancelled() => return Err(Error::cancelled()),
            result = attach => result.map_err(|error: Error| match error.code {
                ErrorCode::NotFound => Error::new(
                    ErrorCode::NotFound,
                    "This managed session no longer exists. It ended, expired or the server restarted.",
                ),
                _ => error,
            })?,
        };
        client.remember_connected(self.host_id).await;
        let (input, inputs) = mpsc::channel(TRANSPORT_QUEUE);
        let (events, output) = mpsc::channel(TRANSPORT_QUEUE);
        let (control, controls) = mpsc::channel(1);
        *self
            .take_control
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(control);
        let pump = Pump {
            events,
            cursor: self.cursor.clone(),
            controls: self.controls.clone(),
            client: self.client.clone(),
        };
        tokio::spawn(pump.run(socket, inputs, controls));
        Ok(TerminalTransport { input, output })
    }
}

struct Pump {
    events: mpsc::Sender<TransportEvent>,
    cursor: Arc<AtomicU64>,
    controls: watch::Sender<bool>,
    client: Weak<Inner>,
}

impl Pump {
    async fn run(
        self,
        socket: Socket,
        mut inputs: mpsc::Receiver<TransportInput>,
        mut controls: mpsc::Receiver<ManagedControl>,
    ) {
        let (mut sink, mut source) = socket.0.split();
        let up = async {
            loop {
                let message = tokio::select! {
                    input = inputs.recv() => match input {
                        // A request for control can overtake input that still waits here.
                        // What was typed while watching must never run.
                        Some(TransportInput::Data(_)) if !*self.controls.borrow() => continue,
                        Some(TransportInput::Data(data)) => Message::Binary(data),
                        Some(TransportInput::Resize { cols, rows }) => {
                            control(&ManagedControl::Resize { cols, rows })
                        }
                        // Leaving does not end the session on the server.
                        Some(TransportInput::Close) | None => {
                            let _ = sink.send(Message::Close(None)).await;
                            return (None, None);
                        }
                    },
                    Some(request) = controls.recv() => control(&request),
                };
                if sink.send(message).await.is_err() {
                    return (None, Some(lost()));
                }
            }
        };
        let down = async {
            while let Ok(Some(Ok(message))) = tokio::time::timeout(SILENCE, source.next()).await {
                match message {
                    Message::Binary(frame) => {
                        if !self.output(&frame).await {
                            break;
                        }
                    }
                    Message::Text(text) => match serde_json::from_str(&text) {
                        Ok(ManagedControl::Controller { is_you }) => self.controller(is_you),
                        Ok(ManagedControl::Ended { exit_code, error }) => {
                            return (exit_code, error.map(shown));
                        }
                        _ => break,
                    },
                    Message::Ping(_) | Message::Pong(_) => {}
                    _ => break,
                }
            }
            (None, Some(lost()))
        };
        let (exit_code, error) = tokio::select! {
            end = up => end,
            end = down => end,
        };
        let _ = self
            .events
            .send(TransportEvent::Closed { exit_code, error })
            .await;
    }

    /// `cursor: u64 LE | gap: u8 | data`
    async fn output(&self, frame: &Bytes) -> bool {
        let Some((start, rest)) = frame.split_first_chunk::<8>() else {
            return false;
        };
        let Some(data) = rest.get(1..) else {
            return false;
        };
        let end = u64::from_le_bytes(*start).saturating_add(data.len() as u64);
        let data = frame.slice(9..);
        let sent = self.events.send(TransportEvent::Data(data)).await.is_ok();
        self.cursor.store(end, Ordering::Relaxed);
        sent
    }

    fn controller(&self, is_you: bool) {
        if self.controls.send_replace(is_you) != is_you
            && let Some(inner) = self.client.upgrade()
        {
            Client { inner }.emit(ClientEvent::SessionsChanged);
        }
    }
}

fn control(value: &ManagedControl) -> Message {
    Message::Text(serde_json::to_string(value).unwrap_or_default().into())
}

fn lost() -> Error {
    Error::new(
        ErrorCode::Disconnected,
        "The connection to your server was lost.",
    )
}

impl Client {
    pub async fn managed_sessions(&self) -> Result<Vec<ManagedSession>> {
        self.server().await?.managed_sessions().await
    }

    /// Ends a session on the server, for every device.
    pub async fn end_managed_session(&self, id: Uuid) -> Result<()> {
        self.server().await?.close_managed(id).await
    }
}
