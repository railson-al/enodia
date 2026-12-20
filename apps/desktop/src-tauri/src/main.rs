#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Desktop composition root. Commands are thin: validation, secrets and I/O
//! belong to `enodia-client`.

mod clipboard;
mod commands;
mod files;
mod sftp;
mod sync;
mod terminal;
mod window;

use std::sync::Arc;

use enodia_client::Client;
use enodia_vault::OsKeyStore;
use tauri::{Emitter, Manager};

fn main() {
    // Off by default. Enodia never logs terminal data, commands or secrets.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("ENODIA_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("off")),
        )
        .init();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            let keystore = Arc::new(OsKeyStore::new("dev.enodia.desktop"));
            let client = tauri::async_runtime::block_on(Client::open(&directory, keystore))?;
            let mut events = client.events();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match events.recv().await {
                        Ok(event) => {
                            let _ = handle.emit("client-event", event);
                        }
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return,
                    }
                }
            });
            let mut transfers = client.transfer_events();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match transfers.recv().await {
                        Ok(info) => {
                            let _ = handle.emit("transfer", info);
                        }
                        // The view reads the full list again.
                        Err(RecvError::Lagged(_)) => {
                            let _ = handle.emit("transfers-lagged", ());
                        }
                        Err(RecvError::Closed) => return,
                    }
                }
            });
            app.manage(client);
            app.manage(terminal::Views::default());
            // Last: the page may call any command as soon as it loads.
            window::open(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            clipboard::clipboard_read,
            commands::vault_status,
            commands::user_activity,
            commands::vault_create,
            commands::vault_unlock,
            commands::vault_lock,
            commands::vault_set_password,
            commands::vault_set_keychain,
            commands::preferences_get,
            commands::preferences_set,
            commands::host_list,
            commands::host_save,
            commands::host_duplicate,
            commands::host_delete,
            commands::host_arrange,
            commands::host_test,
            commands::host_unsaved,
            commands::host_last_connected,
            commands::group_list,
            commands::group_save,
            commands::group_delete,
            commands::identity_list,
            commands::identity_generate,
            commands::identity_import,
            commands::identity_add_password,
            commands::identity_rename,
            commands::identity_delete,
            commands::known_host_list,
            commands::known_host_trust,
            commands::known_host_forget,
            commands::layout_load,
            commands::layout_save,
            commands::snippet_list,
            commands::snippet_save,
            commands::snippet_delete,
            commands::snippet_review,
            commands::workspace_list,
            commands::workspace_save,
            commands::workspace_delete,
            commands::host_metrics,
            commands::tmux_list,
            commands::tmux_end,
            sftp::sftp_open,
            sftp::sftp_close,
            sftp::sftp_list,
            sftp::sftp_create_directory,
            sftp::sftp_rename,
            sftp::sftp_delete,
            sftp::sftp_upload,
            sftp::sftp_download,
            sftp::transfer_list,
            sftp::transfer_cancel,
            sftp::transfer_retry,
            sftp::transfer_clear,
            sftp::openssh_preview,
            sftp::openssh_includes,
            sftp::openssh_import,
            sync::sync_overview,
            sync::sync_setup,
            sync::sync_now,
            sync::sync_disable,
            sync::peers_enable,
            sync::peers_disable,
            sync::peers_relay,
            sync::peer_address,
            sync::device_revoke,
            sync::conflict_list,
            sync::conflict_resolve,
            sync::pairing_state,
            sync::pairing_invite,
            sync::pairing_join,
            sync::pairing_decide,
            sync::pairing_cancel,
            sync::managed_list,
            sync::managed_end,
            files::identity_pick_key,
            files::identity_export,
            files::backup_export,
            files::backup_restore,
            terminal::session_open,
            terminal::session_list,
            terminal::session_subscribe,
            terminal::session_unsubscribe,
            terminal::session_ack,
            terminal::session_write,
            terminal::session_resize,
            terminal::session_reconnect,
            terminal::session_authenticate,
            terminal::session_take_control,
            terminal::session_close,
            window::window_chrome,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_, _| {}),
        Err(error) => {
            eprintln!("Enodia could not start: {error}");
            std::process::exit(1);
        }
    }
}
