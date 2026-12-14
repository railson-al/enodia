//! Remote files. Local paths are chosen in native dialogs and stay in Rust.

use std::path::PathBuf;

use enodia_client::{
    Client, Direction, ImportPreview, ImportReport, ImportSelection, TransferInfo,
};
use enodia_core::{Error, Result};
use enodia_sftp::{Listing, child, local_name};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::files::{pick_directory, pick_file, pick_files};

type App<'a> = State<'a, Client>;

#[tauri::command]
pub async fn sftp_open(
    app: App<'_>,
    host_id: Uuid,
    password: Option<Zeroizing<String>>,
) -> Result<()> {
    app.touch();
    app.open_files(host_id, password).await
}

#[tauri::command]
pub fn sftp_close(app: App<'_>, host_id: Uuid) {
    app.close_files(host_id);
}

#[tauri::command]
pub async fn sftp_list(app: App<'_>, host_id: Uuid, path: Option<String>) -> Result<Listing> {
    app.touch();
    app.list_files(host_id, path.as_deref()).await
}

#[tauri::command]
pub async fn sftp_create_directory(
    app: App<'_>,
    host_id: Uuid,
    directory: String,
    name: String,
) -> Result<()> {
    app.touch();
    app.files(host_id)?
        .create_directory(&directory, &name)
        .await
}

#[tauri::command]
pub async fn sftp_rename(
    app: App<'_>,
    host_id: Uuid,
    directory: String,
    from: String,
    to: String,
) -> Result<()> {
    app.touch();
    app.files(host_id)?.rename(&directory, &from, &to).await
}

#[tauri::command]
pub async fn sftp_delete(
    app: App<'_>,
    host_id: Uuid,
    directory: String,
    name: String,
) -> Result<()> {
    app.touch();
    app.files(host_id)?.delete(&directory, &name).await
}

/// Returns how many uploads started; zero when cancelled.
#[tauri::command]
pub async fn sftp_upload(
    handle: AppHandle,
    app: App<'_>,
    host_id: Uuid,
    directory: String,
) -> Result<usize> {
    app.touch();
    let files = pick_files(&handle, "Upload files").await;
    let jobs = files
        .into_iter()
        .map(|local| {
            let name = local
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| Error::invalid("This name cannot be used."))?;
            let remote = child(&directory, name)?;
            Ok((local, remote))
        })
        .collect::<Result<Vec<_>>>()?;
    let count = jobs.len();
    app.start_transfers(host_id, Direction::Upload, jobs)?;
    Ok(count)
}

/// Downloads files of one directory into a folder the user chooses.
#[tauri::command]
pub async fn sftp_download(
    handle: AppHandle,
    app: App<'_>,
    host_id: Uuid,
    directory: String,
    names: Vec<String>,
) -> Result<usize> {
    app.touch();
    // Checked before asking: server names must not choose the local path.
    let files = names
        .iter()
        .map(|name| Ok((local_name(name)?, child(&directory, name)?)))
        .collect::<Result<Vec<_>>>()?;
    let Some(target) = pick_directory(&handle, "Download to").await else {
        return Ok(0);
    };
    let jobs: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|(name, remote)| (target.join(name), remote))
        .collect();
    let count = jobs.len();
    app.start_transfers(host_id, Direction::Download, jobs)?;
    Ok(count)
}

#[tauri::command]
pub fn transfer_list(app: App<'_>) -> Vec<TransferInfo> {
    app.transfers()
}

#[tauri::command]
pub fn transfer_cancel(app: App<'_>, id: Uuid) -> Result<()> {
    app.cancel_transfer(id)
}

#[tauri::command]
pub async fn transfer_retry(app: App<'_>, id: Uuid, overwrite: bool) -> Result<()> {
    app.retry_transfer(id, overwrite)
}

#[tauri::command]
pub fn transfer_clear(app: App<'_>) {
    app.clear_transfers();
}

/// Previews `~/.ssh/config`, or a file the user picks. `None` when cancelled.
#[tauri::command]
pub async fn openssh_preview(
    handle: AppHandle,
    app: App<'_>,
    choose: bool,
) -> Result<Option<ImportPreview>> {
    app.touch();
    let home = handle
        .path()
        .home_dir()
        .map_err(|_| Error::internal("The home folder was not found."))?;
    let file = if choose {
        match pick_file(&handle, "Choose an SSH configuration file").await {
            Some(file) => file,
            None => return Ok(None),
        }
    } else {
        home.join(".ssh").join("config")
    };
    app.preview_openssh(file, home, false).await.map(Some)
}

#[tauri::command]
pub async fn openssh_includes(app: App<'_>) -> Result<ImportPreview> {
    app.touch();
    app.preview_openssh_includes().await
}

#[tauri::command]
pub async fn openssh_import(app: App<'_>, selection: ImportSelection) -> Result<ImportReport> {
    app.touch();
    app.import_openssh(selection).await
}
