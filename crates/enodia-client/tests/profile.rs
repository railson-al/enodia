#![allow(clippy::unwrap_used)]
//! Profile behaviour that needs no network.

mod common;

use std::sync::Arc;
#[cfg(unix)]
use std::time::Duration;

use common::*;
use enodia_client::{Client, Preferences, VaultState};
#[cfg(unix)]
use enodia_client::{OpenRequest, SessionSource};
use enodia_core::{ErrorCode, domain::HostDraft};
#[cfg(unix)]
use enodia_session::SessionState;

fn local_draft() -> HostDraft {
    HostDraft {
        id: None,
        name: "db".into(),
        address: "db.example.com".into(),
        port: 22,
        username: "root".into(),
        identity_id: None,
        group_id: None,
        tags: vec!["prod".into()],
        notes: String::new(),
        session_mode: Default::default(),
        environment: Default::default(),
        icon: None,
        color: None,
    }
}

#[tokio::test]
async fn vault_lifecycle_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    client.library().save_host(local_draft()).await.unwrap();
    client.lock_vault();
    assert_eq!(
        client.library().hosts().await.unwrap_err().code,
        ErrorCode::VaultLocked
    );
    drop(client);

    let client = Client::open(dir.path(), Arc::new(NoKeyStore))
        .await
        .unwrap();
    assert_eq!(
        client.vault_status().await.unwrap().state,
        VaultState::Locked
    );
    let wrong = client.unlock_vault(Some(secret("not the password"))).await;
    assert_eq!(wrong.unwrap_err().code, ErrorCode::WrongPassword);
    client.unlock_vault(Some(secret(MASTER))).await.unwrap();
    assert_eq!(client.library().hosts().await.unwrap()[0].name, "db");

    let wrong = client
        .set_master_password(Some(secret("nope nope")), Some(secret("another password")))
        .await;
    assert_eq!(wrong.unwrap_err().code, ErrorCode::WrongPassword);
    client
        .set_master_password(Some(secret(MASTER)), Some(secret("another password")))
        .await
        .unwrap();
    client.lock_vault();
    assert!(client.unlock_vault(Some(secret(MASTER))).await.is_err());
    client
        .unlock_vault(Some(secret("another password")))
        .await
        .unwrap();
}

#[tokio::test]
async fn without_key_store_a_password_is_mandatory() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::open(dir.path(), Arc::new(NoKeyStore))
        .await
        .unwrap();
    assert!(client.create_vault(None, true).await.is_err());
    assert!(client.create_vault(None, false).await.is_err());
    assert_eq!(
        client.vault_status().await.unwrap().state,
        VaultState::Uninitialized
    );
}

#[tokio::test]
async fn backup_restores_credentials_into_a_clean_profile() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let client = profile(old.path()).await;
    let key = client.generate_key("laptop".into()).await.unwrap();
    let draft = HostDraft {
        identity_id: Some(key.id),
        ..local_draft()
    };
    let host = client.library().save_host(draft).await.unwrap();
    // Like a key export, a backup needs the master password.
    for wrong in [None, Some(secret("not it"))] {
        let refused = client
            .export_backup(wrong, secret("backup passphrase"))
            .await;
        assert!(refused.is_err());
    }
    let file = client
        .export_backup(Some(secret(MASTER)), secret("backup passphrase"))
        .await
        .unwrap();

    let restored = profile(new.path()).await;
    let wrong = restored
        .restore_backup(file.clone(), secret("wrong passphrase"))
        .await;
    assert_eq!(wrong.unwrap_err().code, ErrorCode::WrongPassword);
    assert!(restored.library().hosts().await.unwrap().is_empty());
    assert_eq!(
        restored
            .restore_backup(file, secret("backup passphrase"))
            .await
            .unwrap(),
        2
    );
    assert_eq!(restored.library().hosts().await.unwrap(), [host]);
    let (a, b) = (
        client
            .export_private_key(key.id, Some(secret(MASTER)))
            .await
            .unwrap(),
        restored
            .export_private_key(key.id, Some(secret(MASTER)))
            .await
            .unwrap(),
    );
    assert_eq!(a, b);
    assert!(restored.export_private_key(key.id, None).await.is_err());
    assert!(restored.sessions().is_empty());
}

#[tokio::test]
async fn preferences_persist_and_are_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let changed = Preferences {
        terminal_font_size: 16,
        ..client.preferences()
    };
    client.set_preferences(changed.clone()).await.unwrap();
    let silly = Preferences {
        terminal_font_size: 200,
        ..changed.clone()
    };
    assert!(client.set_preferences(silly).await.is_err());
    let again = Client::open(dir.path(), Arc::new(NoKeyStore))
        .await
        .unwrap();
    assert_eq!(again.preferences(), changed);
}

#[cfg(unix)]
#[tokio::test]
async fn local_sessions_survive_lock_unless_configured() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let shell = Preferences {
        shell: "/bin/sh".into(),
        ..client.preferences()
    };
    client.set_preferences(shell.clone()).await.unwrap();
    let request = OpenRequest {
        source: SessionSource::Local,
        cols: 80,
        rows: 24,
    };
    let id = client.open_session(request).await.unwrap().id;
    assert!(matches!(
        settled(&client, id).await,
        SessionState::Connected
    ));
    client.lock_vault();
    run(&client, id, "echo a$((1+1))b", "a2b").await;
    let strict = Preferences {
        close_sessions_on_lock: true,
        ..shell
    };
    client.set_preferences(strict).await.unwrap();
    client.unlock_vault(Some(secret(MASTER))).await.unwrap();
    client.lock_vault();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(client.sessions().is_empty());
}

#[tokio::test]
async fn an_address_can_be_used_without_saving_it() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let open = |user: &str, address: &str| client.unsaved_host(user.into(), address.into(), 22);
    let host = open("root", "db.example.com").unwrap();
    assert_eq!(open("root", "db.example.com").unwrap().id, host.id);
    assert_ne!(open("admin", "db.example.com").unwrap().id, host.id);
    assert!(open("root", "-oProxyCommand=x").is_err());
    assert!(client.library().hosts().await.unwrap().is_empty());
    for number in 2..100 {
        open("root", &format!("h{number}")).unwrap();
    }
    assert_eq!(
        open("root", "one-too-many").unwrap_err().code,
        ErrorCode::LimitExceeded
    );
}

#[tokio::test]
async fn a_managed_host_cannot_be_tested_from_here() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let draft = HostDraft {
        session_mode: enodia_core::domain::SessionMode::Managed,
        ..local_draft()
    };
    let refused = client.test_host(draft).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::Unsupported);
}
