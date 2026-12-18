//! Desktops that sync directly, without any server.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{path::Path, sync::Arc, time::Duration};

use common::{MASTER, NoKeyStore, names, pair, pairing, profile, save_host, secret};
use enodia_client::{Client, ClientEvent, PairingState, PeerInfo, PeersStatus};
use enodia_core::{ErrorCode, domain::Host};
use uuid::Uuid;

async fn until(what: &str, check: impl AsyncFn() -> bool) {
    for _ in 0..600 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("never happened: {what}");
}

async fn status(client: &Client) -> PeersStatus {
    client.sync_overview().await.unwrap().peers.unwrap()
}

async fn peer(client: &Client, name: &str) -> PeerInfo {
    let overview = client.sync_overview().await.unwrap();
    let id = overview.devices.iter().find(|d| d.name == name).unwrap().id;
    let peers = overview.peers.unwrap().peers;
    peers.into_iter().find(|p| p.id == id).unwrap()
}

/// As the desktop does after an edit.
async fn edit(client: &Client, name: &str, id: Option<Uuid>) -> Host {
    let host = save_host(client, name, id).await;
    client.emit(ClientEvent::LibraryChanged);
    host
}

async fn first(directory: &Path, name: &str) -> Client {
    let client = profile(directory).await;
    client.peers_enable(name).await.unwrap();
    until("listening", async || status(&client).await.listening).await;
    client
}

#[tokio::test(flavor = "multi_thread")]
async fn desktops_sync_without_a_server() {
    let directories: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let a = first(directories[0].path(), "A").await;
    edit(&a, "before", None).await;
    let b = profile(directories[1].path()).await;
    pair(&a, &b, "B").await;
    until("the library arrives", async || {
        names(&b).await == ["before"]
    })
    .await;
    let port = status(&a).await.address;

    // Edits travel both ways by themselves.
    let host = edit(&b, "from-b", None).await;
    until("b to a", async || names(&a).await.len() == 2).await;
    edit(&a, "from-a", None).await;
    until("a to b", async || names(&b).await.len() == 3).await;
    until("both are connected", async || {
        peer(&a, "B").await.connected && peer(&b, "A").await.connected
    })
    .await;

    // A locked device does not answer. Work goes on and arrives later.
    a.lock_vault();
    until("b notices", async || {
        let peer = peer(&b, "A").await;
        !peer.connected && peer.error.is_some_and(|e| e.code == ErrorCode::Unreachable)
    })
    .await;
    edit(&b, "renamed-offline", Some(host.id)).await;
    a.unlock_vault(Some(secret(MASTER))).await.unwrap();
    until("the offline edit arrives", async || {
        names(&a).await.contains(&"renamed-offline".to_owned())
    })
    .await;
    assert_eq!(status(&a).await.address, port, "the port must not change");

    // A third device is introduced by the first one and finds the second.
    let c = profile(directories[2].path()).await;
    pair(&a, &c, "C").await;
    until("c has the library", async || names(&c).await.len() == 3).await;
    until("b and c connect", async || {
        let devices = b.sync_overview().await.unwrap().devices.len();
        devices == 3 && peer(&b, "C").await.connected && peer(&c, "B").await.connected
    })
    .await;
    a.lock_vault();
    edit(&c, "from-c", None).await;
    until("c to b without a", async || names(&b).await.len() == 4).await;

    // C is revoked by B. A hears it from B and nobody tells C anything new.
    let id = peer(&b, "C").await.id;
    b.revoke_device(id).await.unwrap();
    a.unlock_vault(Some(secret(MASTER))).await.unwrap();
    until("a knows", async || {
        let devices = a.sync_overview().await.unwrap().devices;
        devices.iter().any(|d| d.id == id && d.revoked)
    })
    .await;
    edit(&a, "secret-from-c", None).await;
    until("a to b", async || names(&b).await.len() == 5).await;
    until("c is refused", async || {
        // A device that was still sending when the revocation arrived may tell C.
        if c.sync_overview().await.unwrap().revoked {
            return true;
        }
        let error = peer(&c, "B").await.error;
        error.is_some_and(|e| e.code == ErrorCode::PermissionDenied)
    })
    .await;
    assert_eq!(names(&c).await.len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn pairings_end_cleanly_and_settings_survive_a_restart() {
    let directories: Vec<_> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let a = first(directories[0].path(), "A").await;
    let address = status(&a).await.address;
    let b = profile(directories[1].path()).await;

    // Cancelled: the port goes back to direct sync.
    a.pairing_invite(Some(secret(MASTER))).await.unwrap();
    pairing(&a, |s| matches!(s, PairingState::Waiting { .. })).await;
    a.pairing_cancel();
    until("listening again", async || status(&a).await.listening).await;
    assert_eq!(status(&a).await.address, address);

    // Refused: nobody joins and both hear about it.
    a.pairing_invite(Some(secret(MASTER))).await.unwrap();
    let waiting = pairing(&a, |s| matches!(s, PairingState::Waiting { .. })).await;
    let PairingState::Waiting { address: at, code } = waiting else {
        unreachable!()
    };
    assert_eq!(at, address);
    b.pairing_join(&at, &code, "B").await.unwrap();
    pairing(&a, |s| matches!(s, PairingState::Compare { .. })).await;
    pairing(&b, |s| matches!(s, PairingState::Compare { .. })).await;
    a.pairing_decide(false).unwrap();
    until("b was refused", async || {
        matches!(b.pairing(), PairingState::Failed { error } if error.code == ErrorCode::PermissionDenied)
    })
    .await;
    assert!(!b.sync_overview().await.unwrap().enabled);
    assert_eq!(a.sync_overview().await.unwrap().devices.len(), 1);

    pair(&a, &b, "B").await;
    until("connected", async || peer(&b, "A").await.connected).await;

    // Bad input is explained before anything is stored.
    for text in [
        "nonsense",
        "1.2.3.4",
        "10.0.0.1:1 relay=https://r.example.com",
    ] {
        let id = peer(&a, "B").await.id;
        let error = a.peer_address(id, text).await.unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert!(
        a.peers_relay(Some("http://relay.example.com"))
            .await
            .is_err()
    );

    // After a restart the devices find each other again.
    drop(b);
    until("b left", async || !peer(&a, "B").await.connected).await;
    edit(&a, "while-closed", None).await;
    let b = loop {
        // The old instance may still be closing its files.
        match Client::open(directories[1].path(), Arc::new(NoKeyStore)).await {
            Ok(client) => break client,
            Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
        }
    };
    b.unlock_vault(Some(secret(MASTER))).await.unwrap();
    until("caught up", async || names(&b).await == ["while-closed"]).await;

    // Off means nothing listens and no address is kept.
    a.peers_disable().await.unwrap();
    assert!(a.sync_overview().await.unwrap().peers.is_none());
    until("a left", async || !peer(&b, "A").await.connected).await;
    a.sync_disable().await.unwrap();
    assert!(!a.sync_overview().await.unwrap().enabled);
    assert_eq!(names(&a).await, ["while-closed"]);
}
