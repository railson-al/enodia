use std::collections::HashMap;

use enodia_client::{Client, ClientEvent, HostMetrics, Preferences, TmuxSession, VaultStatus};
use enodia_core::{
    Result,
    domain::{Group, Host, HostDraft, IdentitySummary, KnownHost, Snippet, WorkspaceLayout},
    error::HostKeyDetails,
};
use tauri::State;
use uuid::Uuid;
use zeroize::Zeroizing;

type Secret = Zeroizing<String>;
type App<'a> = State<'a, Client>;

/// Passes a library result on after telling every view to refresh.
fn changed<T>(app: &Client, result: Result<T>) -> Result<T> {
    if result.is_ok() {
        app.emit(ClientEvent::LibraryChanged);
    }
    app.touch();
    result
}

#[tauri::command]
pub async fn vault_status(app: App<'_>) -> Result<VaultStatus> {
    app.vault_status().await
}

#[tauri::command]
pub async fn vault_create(app: App<'_>, password: Option<Secret>, keychain: bool) -> Result<()> {
    app.create_vault(password, keychain).await
}

#[tauri::command]
pub async fn vault_unlock(app: App<'_>, password: Option<Secret>) -> Result<()> {
    app.unlock_vault(password).await
}

#[tauri::command]
pub async fn vault_lock(app: App<'_>) -> Result<()> {
    app.lock_vault();
    Ok(())
}

#[tauri::command]
pub async fn vault_set_password(
    app: App<'_>,
    current: Option<Secret>,
    new: Option<Secret>,
) -> Result<()> {
    app.set_master_password(current, new).await
}

#[tauri::command]
pub async fn vault_set_keychain(
    app: App<'_>,
    enabled: bool,
    password: Option<Secret>,
) -> Result<()> {
    app.set_keychain_unlock(enabled, password).await
}

#[tauri::command]
pub fn preferences_get(app: App<'_>) -> Preferences {
    app.preferences()
}

#[tauri::command]
pub async fn preferences_set(app: App<'_>, preferences: Preferences) -> Result<()> {
    app.touch();
    app.set_preferences(preferences).await
}

#[tauri::command]
pub async fn host_list(app: App<'_>) -> Result<Vec<Host>> {
    app.library().hosts().await
}

#[tauri::command]
pub async fn host_save(app: App<'_>, host: HostDraft) -> Result<Host> {
    changed(&app, app.library().save_host(host).await)
}

#[tauri::command]
pub async fn host_duplicate(app: App<'_>, id: Uuid) -> Result<Host> {
    changed(&app, app.library().duplicate_host(id).await)
}

#[tauri::command]
pub async fn host_delete(app: App<'_>, id: Uuid) -> Result<()> {
    changed(&app, app.library().delete_host(id).await)
}

/// Connects and signs in with unsaved settings. Answers in milliseconds.
#[tauri::command]
pub async fn host_test(app: App<'_>, host: HostDraft) -> Result<u64> {
    app.touch();
    let took = app.test_host(host).await?;
    Ok(u64::try_from(took.as_millis()).unwrap_or(u64::MAX))
}

#[tauri::command]
pub async fn host_unsaved(
    app: App<'_>,
    username: String,
    address: String,
    port: u16,
) -> Result<Host> {
    app.touch();
    app.unsaved_host(username, address, port)
}

#[tauri::command]
pub async fn host_last_connected(app: App<'_>) -> Result<HashMap<Uuid, u64>> {
    app.last_connected().await
}

#[tauri::command]
pub async fn host_arrange(app: App<'_>, group_id: Option<Uuid>, ordered: Vec<Uuid>) -> Result<()> {
    changed(&app, app.library().arrange_hosts(group_id, ordered).await)
}

#[tauri::command]
pub async fn group_list(app: App<'_>) -> Result<Vec<Group>> {
    app.library().groups().await
}

#[tauri::command]
pub async fn group_save(app: App<'_>, group: Group) -> Result<Group> {
    changed(&app, app.library().save_group(group).await)
}

#[tauri::command]
pub async fn group_delete(app: App<'_>, id: Uuid, delete_hosts: bool) -> Result<()> {
    changed(&app, app.library().delete_group(id, delete_hosts).await)
}

#[tauri::command]
pub async fn identity_list(app: App<'_>) -> Result<Vec<IdentitySummary>> {
    app.library().identities().await
}

#[tauri::command]
pub async fn identity_generate(app: App<'_>, name: String) -> Result<IdentitySummary> {
    app.touch();
    app.generate_key(name).await
}

#[tauri::command]
pub async fn identity_import(
    app: App<'_>,
    name: String,
    private_key: Secret,
    passphrase: Option<Secret>,
) -> Result<IdentitySummary> {
    app.touch();
    app.import_key(name, private_key, passphrase).await
}

#[tauri::command]
pub async fn identity_add_password(
    app: App<'_>,
    name: String,
    password: Secret,
) -> Result<IdentitySummary> {
    app.touch();
    app.add_password(name, password).await
}

#[tauri::command]
pub async fn identity_rename(app: App<'_>, id: Uuid, name: String) -> Result<()> {
    app.touch();
    app.rename_identity(id, name).await
}

#[tauri::command]
pub async fn identity_delete(app: App<'_>, id: Uuid) -> Result<()> {
    changed(&app, app.library().delete_identity(id).await)
}

#[tauri::command]
pub async fn known_host_list(app: App<'_>) -> Result<Vec<KnownHost>> {
    app.library().known_hosts().await
}

#[tauri::command]
pub async fn known_host_trust(app: App<'_>, details: HostKeyDetails) -> Result<()> {
    app.touch();
    app.trust_host(details).await
}

#[tauri::command]
pub async fn known_host_forget(app: App<'_>, id: Uuid) -> Result<()> {
    changed(&app, app.library().forget_known_host(id).await)
}

#[tauri::command]
pub async fn layout_load(app: App<'_>) -> Result<Option<WorkspaceLayout>> {
    app.load_layout().await
}

#[tauri::command]
pub async fn layout_save(app: App<'_>, layout: WorkspaceLayout) -> Result<()> {
    app.save_layout(&layout).await
}

#[tauri::command]
pub async fn snippet_list(app: App<'_>) -> Result<Vec<Snippet>> {
    app.library().snippets().await
}

#[tauri::command]
pub async fn snippet_save(app: App<'_>, snippet: Snippet) -> Result<Snippet> {
    changed(&app, app.library().save_snippet(snippet).await)
}

#[tauri::command]
pub async fn snippet_delete(app: App<'_>, id: Uuid) -> Result<()> {
    changed(&app, app.library().delete_snippet(id).await)
}

/// Why a text needs an explicit review before it runs.
#[tauri::command]
pub fn snippet_review(body: String) -> Vec<&'static str> {
    Snippet::review_reasons(&body)
}

#[tauri::command]
pub async fn workspace_list(app: App<'_>) -> Result<Vec<WorkspaceLayout>> {
    app.library().workspaces().await
}

#[tauri::command]
pub async fn workspace_save(app: App<'_>, layout: WorkspaceLayout) -> Result<()> {
    changed(&app, app.library().save_workspace(layout).await)
}

#[tauri::command]
pub async fn workspace_delete(app: App<'_>, id: Uuid) -> Result<()> {
    changed(&app, app.library().delete_workspace(id).await)
}

#[tauri::command]
pub async fn tmux_list(
    app: App<'_>,
    host_id: Uuid,
    password: Option<Secret>,
) -> Result<Vec<TmuxSession>> {
    app.touch();
    app.tmux_sessions(host_id, password).await
}

#[tauri::command]
pub async fn tmux_end(app: App<'_>, host_id: Uuid, name: String) -> Result<()> {
    app.touch();
    app.end_tmux_session(host_id, &name).await
}

/// The user pressed a key, pasted or clicked. Postpones the automatic lock.
#[tauri::command]
pub fn user_activity(app: App<'_>) {
    app.touch();
}

/// Asked by the monitor while it is visible, so it is not user activity.
#[tauri::command]
pub async fn host_metrics(app: App<'_>, host_id: Uuid) -> Result<HostMetrics> {
    app.host_metrics(host_id).await
}
