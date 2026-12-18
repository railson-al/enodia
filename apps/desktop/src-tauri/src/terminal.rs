//! Terminal streams between the session supervisor and xterm.js (ADR-002).

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use enodia_client::{Client, OpenRequest, SessionInfo};
use enodia_core::Result;
use enodia_session::{Frame, SessionState, Size};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, State,
    ipc::{Channel, InvokeResponseBody},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

/// Running output forwarders, so a view can stop without ending its session.
#[derive(Default)]
pub struct Views(Mutex<HashMap<(Uuid, u64), CancellationToken>>);

#[derive(Clone, Serialize)]
struct StateEvent {
    id: Uuid,
    state: SessionState,
}

/// `cursor: u64 LE | gap: u8 | data`
fn encode(frame: &Frame) -> InvokeResponseBody {
    let mut bytes = Vec::with_capacity(9 + frame.data.len());
    bytes.extend_from_slice(&frame.cursor.to_le_bytes());
    bytes.push(u8::from(frame.gap));
    bytes.extend_from_slice(&frame.data);
    InvokeResponseBody::Raw(bytes)
}

#[tauri::command]
pub async fn session_open(
    handle: AppHandle,
    app: State<'_, Client>,
    request: OpenRequest,
) -> Result<SessionInfo> {
    app.touch();
    let info = app.open_session(request).await?;
    let mut states = app.session(info.id)?.watch();
    tauri::async_runtime::spawn(async move {
        loop {
            let state = states.borrow_and_update().clone();
            let closed = matches!(state, SessionState::Closed);
            let _ = handle.emit("session-state", StateEvent { id: info.id, state });
            if closed || states.changed().await.is_err() {
                return;
            }
        }
    });
    Ok(info)
}

#[tauri::command]
pub fn session_list(app: State<'_, Client>) -> Vec<SessionInfo> {
    app.sessions()
}

/// Streams output to `output` until unsubscribed. Returns the view id to
/// acknowledge with.
#[tauri::command]
pub async fn session_subscribe(
    app: State<'_, Client>,
    views: State<'_, Views>,
    id: Uuid,
    cursor: Option<u64>,
    output: Channel<InvokeResponseBody>,
) -> Result<u64> {
    let mut subscription = app.session(id)?.subscribe(cursor, true);
    let view = subscription.view();
    let token = CancellationToken::new();
    let mut running = views.0.lock().unwrap_or_else(PoisonError::into_inner);
    running.retain(|_, token| !token.is_cancelled());
    running.insert((id, view), token.clone());
    drop(running);
    tauri::async_runtime::spawn(async move {
        loop {
            let frame = tokio::select! {
                () = token.cancelled() => return,
                frame = subscription.next() => frame,
            };
            let Some(frame) = frame else { break };
            if output.send(encode(&frame)).is_err() {
                break;
            }
        }
        token.cancel();
    });
    Ok(view)
}

#[tauri::command]
pub fn session_unsubscribe(views: State<'_, Views>, id: Uuid, view: u64) {
    let mut running = views.0.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(token) = running.remove(&(id, view)) {
        token.cancel();
    }
}

#[tauri::command]
pub fn session_ack(app: State<'_, Client>, id: Uuid, view: u64, cursor: u64) {
    if let Ok(session) = app.session(id) {
        session.ack(view, cursor);
    }
}

/// Not user activity: the terminal also answers queries of the remote host
/// through here. Key presses, pastes and clicks report it with
/// `user_activity` instead.
#[tauri::command]
pub async fn session_write(app: State<'_, Client>, id: Uuid, data: String) -> Result<()> {
    app.session(id)?.write(data.into()).await
}

#[tauri::command]
pub fn session_resize(app: State<'_, Client>, id: Uuid, cols: u16, rows: u16) -> Result<()> {
    app.session(id)?.resize(Size { cols, rows })
}

#[tauri::command]
pub async fn session_reconnect(app: State<'_, Client>, id: Uuid) -> Result<()> {
    app.touch();
    app.session(id)?.reconnect().await
}

#[tauri::command]
pub async fn session_authenticate(
    app: State<'_, Client>,
    id: Uuid,
    password: Zeroizing<String>,
    save: bool,
) -> Result<()> {
    app.touch();
    app.authenticate_session(id, password, save).await
}

#[tauri::command]
pub fn session_close(app: State<'_, Client>, id: Uuid) {
    app.touch();
    app.close_session(id);
}

#[tauri::command]
pub fn session_take_control(app: State<'_, Client>, id: Uuid) -> Result<()> {
    app.touch();
    app.take_control(id)
}
