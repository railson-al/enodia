use enodia_client::{Client, ConflictInfo, ManagedSession, PairingState, SyncOverview};
use enodia_core::Result;
use tauri::State;
use uuid::Uuid;
use zeroize::Zeroizing;

type App<'a> = State<'a, Client>;

#[tauri::command]
pub async fn sync_overview(app: App<'_>) -> Result<SyncOverview> {
    app.sync_overview().await
}

#[tauri::command]
pub async fn sync_setup(
    app: App<'_>,
    url: String,
    token: Zeroizing<String>,
    device_name: String,
) -> Result<()> {
    app.touch();
    app.sync_setup(&url, token, &device_name).await
}

#[tauri::command]
pub async fn sync_now(app: App<'_>) -> Result<()> {
    app.touch();
    app.sync_now().await
}

#[tauri::command]
pub async fn sync_disable(app: App<'_>) -> Result<()> {
    app.touch();
    app.sync_disable().await
}

#[tauri::command]
pub async fn peers_enable(app: App<'_>, device_name: String) -> Result<()> {
    app.touch();
    app.peers_enable(&device_name).await
}

#[tauri::command]
pub async fn peers_disable(app: App<'_>) -> Result<()> {
    app.touch();
    app.peers_disable().await
}

#[tauri::command]
pub async fn peers_relay(app: App<'_>, relay: Option<String>) -> Result<()> {
    app.touch();
    app.peers_relay(relay.as_deref()).await
}

#[tauri::command]
pub async fn peer_address(app: App<'_>, id: Uuid, address: String) -> Result<()> {
    app.touch();
    app.peer_address(id, &address).await
}

#[tauri::command]
pub async fn device_revoke(app: App<'_>, id: Uuid) -> Result<()> {
    app.touch();
    app.revoke_device(id).await
}

#[tauri::command]
pub async fn conflict_list(app: App<'_>) -> Result<Vec<ConflictInfo>> {
    app.conflicts().await
}

#[tauri::command]
pub async fn conflict_resolve(
    app: App<'_>,
    id: Uuid,
    keep: Option<Uuid>,
    seen: Vec<Uuid>,
) -> Result<()> {
    app.touch();
    app.resolve_conflict(id, keep, &seen).await
}

#[tauri::command]
pub fn pairing_state(app: App<'_>) -> PairingState {
    app.pairing()
}

#[tauri::command]
pub async fn pairing_invite(app: App<'_>, password: Option<Zeroizing<String>>) -> Result<()> {
    app.touch();
    app.pairing_invite(password).await
}

#[tauri::command]
pub async fn pairing_join(
    app: App<'_>,
    address: String,
    code: Zeroizing<String>,
    device_name: String,
) -> Result<()> {
    app.touch();
    app.pairing_join(&address, &code, &device_name).await
}

#[tauri::command]
pub fn pairing_decide(app: App<'_>, accept: bool) -> Result<()> {
    app.touch();
    app.pairing_decide(accept)
}

#[tauri::command]
pub fn pairing_cancel(app: App<'_>) {
    app.pairing_cancel();
}

#[tauri::command]
pub async fn managed_list(app: App<'_>) -> Result<Vec<ManagedSession>> {
    app.managed_sessions().await
}

#[tauri::command]
pub async fn managed_end(app: App<'_>, id: Uuid) -> Result<()> {
    app.touch();
    app.end_managed_session(id).await
}
