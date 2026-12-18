//! Commands that touch user files. Native dialogs are opened from Rust, so the
//! WebView never receives file system access or chooses a path by itself.

use std::path::{Path, PathBuf};

use enodia_client::Client;
use enodia_core::{Error, ErrorCode, Result, domain::IdentitySummary};
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use tokio::{io::AsyncReadExt, sync::oneshot};
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_KEY: u64 = 64 * 1024;

/// Debug builds can answer dialogs from the environment, because WebDriver
/// cannot operate native ones.
fn scripted() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        std::env::var_os("ENODIA_TEST_DIALOG").map(PathBuf::from)
    } else {
        None
    }
}

/// `None` means the user cancelled.
pub async fn pick_file(app: &AppHandle, title: &str) -> Option<PathBuf> {
    if let Some(path) = scripted() {
        return Some(path);
    }
    let (send, receive) = oneshot::channel();
    app.dialog().file().set_title(title).pick_file(move |path| {
        let _ = send.send(path);
    });
    receive.await.ok().flatten()?.into_path().ok()
}

/// Empty means the user cancelled.
pub async fn pick_files(app: &AppHandle, title: &str) -> Vec<PathBuf> {
    if let Some(path) = scripted() {
        return vec![path];
    }
    let (send, receive) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_files(move |paths| {
            let _ = send.send(paths);
        });
    let paths = receive.await.ok().flatten().unwrap_or_default();
    paths
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .collect()
}

pub async fn pick_directory(app: &AppHandle, title: &str) -> Option<PathBuf> {
    if let Some(path) = scripted() {
        return path.parent().map(Path::to_owned);
    }
    let (send, receive) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |path| {
            let _ = send.send(path);
        });
    receive.await.ok().flatten()?.into_path().ok()
}

pub async fn pick_target(app: &AppHandle, title: &str, name: &str) -> Option<PathBuf> {
    if let Some(path) = scripted() {
        return Some(path);
    }
    let (send, receive) = oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .set_file_name(name)
        .save_file(move |path| {
            let _ = send.send(path);
        });
    receive.await.ok().flatten()?.into_path().ok()
}

pub async fn read_limited(path: &Path, limit: u64) -> Result<Zeroizing<Vec<u8>>> {
    let unreadable = |_| Error::new(ErrorCode::PermissionDenied, "The file could not be read.");
    let file = tokio::fs::File::open(path).await.map_err(unreadable)?;
    let mut bytes = Zeroizing::new(Vec::new());
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(unreadable)?;
    if bytes.len() as u64 > limit {
        return Err(Error::new(
            ErrorCode::LimitExceeded,
            "The file is too large.",
        ));
    }
    Ok(bytes)
}

/// Writes a file readable only by the user. The save dialog already asked
/// about replacing an existing one.
async fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use tokio::io::AsyncWriteExt;
    let failed = |_| {
        Error::new(
            ErrorCode::PermissionDenied,
            "The file could not be written.",
        )
    };
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await.map_err(failed)?;
    // `mode` only applies to new files.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))
            .await
            .map_err(failed)?;
    }
    file.write_all(bytes).await.map_err(failed)?;
    file.sync_all().await.map_err(failed)
}

/// Lets the user choose a private key file and imports it. Returns `false`
/// when cancelled.
#[tauri::command]
pub async fn identity_pick_key(
    handle: AppHandle,
    app: State<'_, Client>,
    name: String,
    passphrase: Option<Zeroizing<String>>,
) -> Result<Option<IdentitySummary>> {
    app.touch();
    let Some(path) = pick_file(&handle, "Import private key").await else {
        return Ok(None);
    };
    let bytes = read_limited(&path, MAX_KEY).await?;
    let pem = std::str::from_utf8(&bytes)
        .map(|text| Zeroizing::new(text.to_owned()))
        .map_err(|_| Error::invalid("This is not a supported private key."))?;
    app.import_key(name, pem, passphrase).await.map(Some)
}

#[tauri::command]
pub async fn identity_export(
    handle: AppHandle,
    app: State<'_, Client>,
    id: Uuid,
    password: Option<Zeroizing<String>>,
) -> Result<bool> {
    app.touch();
    let key = app.export_private_key(id, password).await?;
    let Some(path) = pick_target(&handle, "Export private key", "id_enodia").await else {
        return Ok(false);
    };
    write_private(&path, key.as_bytes()).await?;
    Ok(true)
}

#[tauri::command]
pub async fn backup_export(
    handle: AppHandle,
    app: State<'_, Client>,
    password: Option<Zeroizing<String>>,
    passphrase: Zeroizing<String>,
) -> Result<bool> {
    app.touch();
    let file = app.export_backup(password, passphrase).await?;
    let Some(path) = pick_target(&handle, "Export backup", "enodia.backup.json").await else {
        return Ok(false);
    };
    write_private(&path, &file).await?;
    Ok(true)
}

/// Returns how many records were restored, or `None` when cancelled.
#[tauri::command]
pub async fn backup_restore(
    handle: AppHandle,
    app: State<'_, Client>,
    passphrase: Zeroizing<String>,
) -> Result<Option<usize>> {
    app.touch();
    let Some(path) = pick_file(&handle, "Restore backup").await else {
        return Ok(None);
    };
    let file = read_limited(&path, enodia_vault::backup::MAX_SIZE).await?;
    app.restore_backup(file.to_vec(), passphrase)
        .await
        .map(Some)
}
