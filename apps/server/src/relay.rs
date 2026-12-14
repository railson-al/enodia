//! Opaque tunnel to an allowed host. SSH, including the check of the host's
//! identity, happens on the desktop.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axum::{
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    response::Response,
};
use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::api::RelayTarget;
use futures_util::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use uuid::Uuid;

use crate::app::{Answer, App, Shared, SignedIn};

const PER_DEVICE: usize = 32;
const FRAME: usize = 64 * 1024;
const FIRST_MESSAGE: Duration = Duration::from_secs(10);
/// A device that answers no ping for this long is gone.
pub const PING: Duration = Duration::from_secs(30);
pub const SILENCE: Duration = Duration::from_secs(90);

#[derive(Default)]
pub struct Relays(Mutex<HashMap<Uuid, usize>>);

/// Frees its slot when the tunnel ends for any reason.
struct Slot {
    app: Arc<App>,
    device: Uuid,
}

impl Slot {
    fn take(app: &Arc<App>, device: Uuid) -> Result<Self> {
        let mut open = app.relays.0.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(device).or_default();
        if *count >= PER_DEVICE {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many relayed connections. Close some first.",
            ));
        }
        *count += 1;
        Ok(Self {
            app: app.clone(),
            device,
        })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut open = self
            .app
            .relays
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.device) {
            *count -= 1;
            if *count == 0 {
                open.remove(&self.device);
            }
        }
    }
}

pub async fn open(
    State(app): Shared,
    SignedIn(device): SignedIn,
    upgrade: WebSocketUpgrade,
) -> Answer<Response> {
    if !app.config.relay {
        return Err(Error::new(
            ErrorCode::Unsupported,
            "The relay is turned off on this server.",
        )
        .into());
    }
    let slot = Slot::take(&app, device)?;
    Ok(upgrade
        .max_message_size(FRAME)
        .max_frame_size(FRAME)
        .on_upgrade(move |socket| async move {
            let app = slot.app.clone();
            tokio::select! {
                () = run(&app, socket) => {}
                () = app.until_closed(device) => {}
            }
            drop(slot);
        }))
}

pub(crate) async fn send_json<T: serde::Serialize>(socket: &mut WebSocket, value: &T) -> bool {
    let Ok(text) = serde_json::to_string(value) else {
        return false;
    };
    socket.send(Message::Text(text.into())).await.is_ok()
}

async fn run(app: &App, mut socket: WebSocket) {
    let first = tokio::time::timeout(FIRST_MESSAGE, socket.recv()).await;
    let Ok(Some(Ok(Message::Text(text)))) = first else {
        return;
    };
    let Ok(target) = serde_json::from_str::<RelayTarget>(&text) else {
        return;
    };
    let connected = app
        .config
        .destinations
        .connect(&target.host, target.port)
        .await;
    // `null` means connected; everything after it is binary.
    match connected {
        Ok(stream) => {
            if send_json(&mut socket, &None::<Error>).await {
                copy(socket, stream).await;
            }
        }
        Err(error) => {
            send_json(&mut socket, &Some(error)).await;
        }
    }
}

/// Nothing accumulates here: each side is read only as fast as the other
/// takes it. The directions are independent, so neither can block the other.
async fn copy(socket: WebSocket, mut stream: TcpStream) {
    let (mut reader, mut writer) = stream.split();
    let (mut sink, mut source) = socket.split();
    let down = async {
        let mut buffer = vec![0; 32 * 1024];
        let mut ping = tokio::time::interval(PING);
        loop {
            let message = tokio::select! {
                read = reader.read(&mut buffer) => match read {
                    Ok(0) | Err(_) => break,
                    Ok(length) => Message::Binary(buffer[..length].to_vec().into()),
                },
                _ = ping.tick() => Message::Ping(Vec::new().into()),
            };
            if sink.send(message).await.is_err() {
                return;
            }
        }
        let _ = sink.send(Message::Close(None)).await;
    };
    let up = async {
        while let Ok(Some(Ok(message))) = tokio::time::timeout(SILENCE, source.next()).await {
            match message {
                Message::Binary(data) => {
                    if writer.write_all(&data).await.is_err() {
                        return;
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {}
                Message::Text(_) | Message::Close(_) => return,
            }
        }
    };
    tokio::select! {
        () = down => {}
        () = up => {}
    }
}
