#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{path::Path, sync::Arc, time::Duration};

use enodia_client::{Client, OpenRequest, PairingState, SessionSource};
use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Host, HostDraft, SessionMode},
};
use enodia_session::SessionState;
use enodia_vault::KeyStore;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const PASSWORD: &str = "correct-horse";
pub const MASTER: &str = "a master password";

/// Stands for a system without Secret Service, Keychain or similar.
pub struct NoKeyStore;

impl KeyStore for NoKeyStore {
    fn available(&self) -> bool {
        false
    }
    fn get(&self, _: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        Err(Error::new(ErrorCode::VaultUnavailable, "none"))
    }
    fn set(&self, _: &str, _: &[u8]) -> Result<()> {
        Err(Error::new(ErrorCode::VaultUnavailable, "none"))
    }
    fn delete(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

pub fn secret(text: &str) -> Zeroizing<String> {
    Zeroizing::new(text.to_owned())
}

pub async fn profile(directory: &Path) -> Client {
    let client = Client::open(directory, Arc::new(NoKeyStore)).await.unwrap();
    client
        .create_vault(Some(secret(MASTER)), false)
        .await
        .unwrap();
    client
}

pub fn ssh_port() -> u16 {
    std::env::var("ENODIA_TEST_SSH_PORT")
        .expect("run through scripts/with-openssh.sh")
        .parse()
        .unwrap()
}

pub fn draft(identity_id: Option<Uuid>) -> HostDraft {
    HostDraft {
        id: None,
        name: "fixture".into(),
        address: "127.0.0.1".into(),
        port: ssh_port(),
        username: "tester".into(),
        identity_id,
        group_id: None,
        tags: vec![],
        notes: String::new(),
        session_mode: Default::default(),
        environment: Default::default(),
        icon: None,
        color: None,
    }
}

pub async fn open(client: &Client, host: &Host) -> Uuid {
    let source = SessionSource::Host {
        host_id: host.id,
        tmux: None,
        managed: None,
    };
    client
        .open_session(OpenRequest {
            source,
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap()
        .id
}

pub async fn settled(client: &Client, id: Uuid) -> SessionState {
    let mut state = client.session(id).unwrap().watch();
    let done = state.wait_for(|s| {
        matches!(
            s,
            SessionState::Connected | SessionState::Disconnected { .. }
        )
    });
    tokio::time::timeout(Duration::from_secs(30), done)
        .await
        .expect("no outcome")
        .unwrap()
        .clone()
}

pub fn failure(state: SessionState) -> Error {
    match state {
        SessionState::Disconnected {
            error: Some(error), ..
        } => error,
        other => panic!("expected a failure, got {other:?}"),
    }
}

/// Trusts the fixture and opens a connected session.
pub async fn connect(client: &Client, host: &Host) -> Uuid {
    let id = open(client, host).await;
    if let SessionState::Disconnected {
        error: Some(error), ..
    } = settled(client, id).await
    {
        assert_eq!(error.code, ErrorCode::HostKeyUnknown, "{error:?}");
        client.trust_host(*error.host_key.unwrap()).await.unwrap();
        reconnect(client, id).await;
    }
    let state = settled(client, id).await;
    assert!(matches!(state, SessionState::Connected), "{state:?}");
    id
}

pub async fn reconnect(client: &Client, id: Uuid) {
    let session = client.session(id).unwrap();
    let mut state = session.watch();
    state.mark_unchanged();
    session.reconnect().await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), state.changed())
        .await
        .unwrap()
        .unwrap();
}

/// Sends a command and returns the output up to `marker`.
pub async fn run(client: &Client, id: Uuid, command: &str, marker: &str) -> String {
    let session = client.session(id).unwrap();
    let mut view = session.subscribe(None, true);
    session.write(format!("{command}\n").into()).await.unwrap();
    let mut bytes = Vec::new();
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(30), view.next())
            .await
            .unwrap_or_else(|_| panic!("timed out: {}", String::from_utf8_lossy(&bytes)))
            .expect("session ended");
        assert!(!frame.gap, "a paced view must not lose output");
        bytes.extend_from_slice(&frame.data);
        session.ack(view.view(), frame.cursor + frame.data.len() as u64);
        let text = String::from_utf8_lossy(&bytes);
        if text.contains(marker) {
            return text.into_owned();
        }
    }
}

pub async fn pairing(client: &Client, wanted: impl Fn(&PairingState) -> bool) -> PairingState {
    for _ in 0..400 {
        let state = client.pairing();
        if wanted(&state) {
            return state;
        }
        if let PairingState::Failed { error } = &state {
            panic!("pairing failed: {error:?}");
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("pairing stuck at {:?}", client.pairing());
}

pub async fn pair(inviter: &Client, guest: &Client, name: &str) {
    inviter.pairing_invite(Some(secret(MASTER))).await.unwrap();
    let PairingState::Waiting { address, code } =
        pairing(inviter, |s| matches!(s, PairingState::Waiting { .. })).await
    else {
        unreachable!()
    };
    guest.pairing_join(&address, &code, name).await.unwrap();
    let compare = |s: &PairingState| matches!(s, PairingState::Compare { .. });
    let PairingState::Compare {
        short_code: left,
        device,
    } = pairing(inviter, compare).await
    else {
        unreachable!()
    };
    let PairingState::Compare {
        short_code: right, ..
    } = pairing(guest, compare).await
    else {
        unreachable!()
    };
    assert_eq!(left, right);
    assert_eq!(device.as_deref(), Some(name));
    inviter.pairing_decide(true).unwrap();
    for client in [inviter, guest] {
        pairing(client, |s| matches!(s, PairingState::Finished)).await;
    }
    inviter.sync_now().await.unwrap();
    guest.sync_now().await.unwrap();
}

pub async fn save_host(client: &Client, name: &str, id: Option<Uuid>) -> Host {
    client
        .library()
        .save_host(HostDraft {
            id,
            name: name.into(),
            address: "marker.example.com".into(),
            port: 22,
            username: "root".into(),
            identity_id: None,
            group_id: None,
            tags: vec![],
            notes: String::new(),
            session_mode: SessionMode::Direct,
            environment: Default::default(),
            icon: None,
            color: None,
        })
        .await
        .unwrap()
}

pub async fn names(client: &Client) -> Vec<String> {
    let hosts = client.library().hosts().await.unwrap();
    let mut names: Vec<_> = hosts.into_iter().map(|h| h.name).collect();
    names.sort();
    names
}
