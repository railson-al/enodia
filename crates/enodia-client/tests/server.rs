//! Two desktops and a real server, over real sockets.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

use common::{PASSWORD, connect, draft, failure, open, profile, run, secret, settled};
use enodia_client::{Client, OpenRequest, PairingState, SessionSource};
use enodia_core::{
    ErrorCode,
    domain::{Credential, Host, HostDraft, Identity, SessionMode, Snippet},
};
use enodia_server::{App, Config, Destinations};
use enodia_session::SessionState;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Server {
    app: Arc<App>,
    url: String,
    address: SocketAddr,
    stop: CancellationToken,
}

impl Server {
    async fn start(data: &Path, address: Option<SocketAddr>, destinations: &str) -> Self {
        Self::start_with(data, address, destinations, |_| {}).await
    }

    async fn start_with(
        data: &Path,
        address: Option<SocketAddr>,
        destinations: &str,
        adjust: impl FnOnce(&mut Config),
    ) -> Self {
        let wanted = address.unwrap_or_else(|| "127.0.0.1:0".parse().unwrap());
        let listener = loop {
            match tokio::net::TcpListener::bind(wanted).await {
                Ok(listener) => break listener,
                Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
            }
        };
        let address = listener.local_addr().unwrap();
        let url = format!("http://{address}");
        let settings = [
            ("ENODIA_DATA", data.to_str().unwrap().to_owned()),
            ("ENODIA_PUBLIC_URL", url.clone()),
            ("ENODIA_RELAY", (!destinations.is_empty()).to_string()),
            (
                "ENODIA_MANAGED_SESSIONS",
                (!destinations.is_empty()).to_string(),
            ),
            ("ENODIA_DESTINATIONS", destinations.to_owned()),
        ];
        let mut config = Config::from_env(|name| {
            settings
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.clone())
        })
        .unwrap();
        if !destinations.is_empty() {
            config.destinations = Destinations::parse(destinations, false)
                .unwrap()
                .with_loopback_for_tests();
        }
        adjust(&mut config);
        let app = App::new(config).await.unwrap();
        let stop = CancellationToken::new();
        let stopped = stop.clone();
        let running = app.clone();
        tokio::spawn(async move {
            enodia_server::serve(running, listener, stopped.cancelled_owned()).await
        });
        Self {
            app,
            url,
            address,
            stop,
        }
    }

    async fn first_device(&self, client: &Client, name: &str) {
        let token = self.app.store.setup_token().unwrap();
        client.sync_setup(&self.url, token, name).await.unwrap();
        client.sync_now().await.unwrap();
    }
}

async fn pairing(client: &Client, wanted: impl Fn(&PairingState) -> bool) -> PairingState {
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

async fn pair(inviter: &Client, guest: &Client, name: &str) {
    inviter.pairing_invite().await.unwrap();
    let PairingState::Waiting { url, code } =
        pairing(inviter, |s| matches!(s, PairingState::Waiting { .. })).await
    else {
        unreachable!()
    };
    guest.pairing_join(&url, &code, name).await.unwrap();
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

async fn save_host(client: &Client, name: &str, id: Option<Uuid>) -> Host {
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
        })
        .await
        .unwrap()
}

async fn names(client: &Client) -> Vec<String> {
    let hosts = client.library().hosts().await.unwrap();
    let mut names: Vec<_> = hosts.into_iter().map(|h| h.name).collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn two_desktops_sync_through_the_server() {
    let (data, left, right) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let server = Server::start(data.path(), None, "").await;
    let a = profile(left.path()).await;
    let b = profile(right.path()).await;
    let host = save_host(&a, "marker-one", None).await;

    // A wrong setup token changes nothing, and the right one works once.
    let wrong = a
        .sync_setup(&server.url, secret("nope"), "A")
        .await
        .unwrap_err();
    assert_eq!(wrong.code, ErrorCode::AuthenticationFailed);
    assert!(!a.sync_overview().await.unwrap().enabled);
    let token = server.app.store.setup_token().unwrap();
    server.first_device(&a, "marker-laptop").await;
    let again = b.sync_setup(&server.url, token, "B").await.unwrap_err();
    assert_eq!(again.code, ErrorCode::AuthenticationFailed);

    pair(&a, &b, "marker-desktop").await;
    assert_eq!(names(&b).await, ["marker-one"]);

    // The background task alone carries changes both ways.
    save_host(&b, "marker-two", None).await;
    b.emit(enodia_client::ClientEvent::LibraryChanged);
    let arrived = async {
        while names(&a).await.len() < 2 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(15), arrived)
        .await
        .unwrap();

    // Both edit the same host with the server down, then it returns.
    server.stop.cancel();
    drop(server.app);
    assert_eq!(a.sync_now().await.unwrap_err().code, ErrorCode::Unreachable);
    save_host(&a, "marker-from-a", Some(host.id)).await;
    save_host(&b, "marker-from-b", Some(host.id)).await;
    let server = Server::start(data.path(), Some(server.address), "").await;
    a.sync_now().await.unwrap();
    b.sync_now().await.unwrap();
    a.sync_now().await.unwrap();
    let conflict = a.conflicts().await.unwrap().remove(0);
    assert_eq!(conflict.title, "marker-from-a");
    assert_eq!(conflict.others[0].fields[0].value, "marker-from-b");
    assert_eq!(conflict.others[0].device.as_deref(), Some("marker-desktop"));
    let other = conflict.others[0].op_id.unwrap();
    a.resolve_conflict(host.id, Some(other), &[other])
        .await
        .unwrap();
    a.sync_now().await.unwrap();
    b.sync_now().await.unwrap();
    assert_eq!(names(&a).await, ["marker-from-b", "marker-two"]);
    assert_eq!(names(&a).await, names(&b).await);
    assert_eq!(b.sync_overview().await.unwrap().conflicts, 0);

    // Revoked: no new data, and the server closes the door.
    let lost = b.sync_overview().await.unwrap();
    let lost = lost.devices.iter().find(|d| d.is_this).unwrap().id;
    a.revoke_device(lost).await.unwrap();
    save_host(&a, "marker-after", None).await;
    a.sync_now().await.unwrap();
    assert_eq!(
        b.sync_now().await.unwrap_err().code,
        ErrorCode::AuthenticationFailed
    );
    assert_eq!(names(&b).await.len(), 2);

    // Nothing readable is on the server's disk or in its backup.
    let backup = data.path().join("backup.db");
    server.app.store.backup(&backup).await.unwrap();
    assert!(server.app.store.backup(&backup).await.is_err());
    for entry in std::fs::read_dir(data.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"marker"));
    }

    // A server restored from that backup keeps working.
    server.stop.cancel();
    drop(server.app);
    let restored = tempfile::tempdir().unwrap();
    std::fs::copy(&backup, restored.path().join("server.db")).unwrap();
    let server = Server::start(restored.path(), Some(server.address), "").await;
    a.sync_now().await.unwrap();
    assert!(
        b.sync_now().await.is_err(),
        "a revocation survives the restore"
    );
    b.sync_disable().await.unwrap();
    pair(&a, &b, "again").await;
    assert_eq!(names(&a).await, names(&b).await);
    drop(server);
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_codes_are_single_use_and_need_approval() {
    let (data, left, right) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let server = Server::start(data.path(), None, "").await;
    let a = profile(left.path()).await;
    let b = profile(right.path()).await;
    server.first_device(&a, "A").await;

    a.pairing_invite().await.unwrap();
    let PairingState::Waiting { url, code } =
        pairing(&a, |s| matches!(s, PairingState::Waiting { .. })).await
    else {
        unreachable!()
    };
    b.pairing_join(&url, &code, "B").await.unwrap();
    pairing(&a, |s| matches!(s, PairingState::Compare { .. })).await;
    a.pairing_decide(false).unwrap();
    let refused = async {
        while !matches!(b.pairing(), PairingState::Failed { .. }) {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), refused)
        .await
        .unwrap();
    assert!(!b.sync_overview().await.unwrap().enabled);
    assert_eq!(a.sync_overview().await.unwrap().devices.len(), 1);

    // The same code again gets no answer from the inviting device.
    b.pairing_join(&url, &code, "B").await.unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!matches!(b.pairing(), PairingState::Compare { .. }));
    b.pairing_cancel();

    // Cancelled before use.
    a.pairing_invite().await.unwrap();
    let PairingState::Waiting { code, .. } =
        pairing(&a, |s| matches!(s, PairingState::Waiting { .. })).await
    else {
        unreachable!()
    };
    a.pairing_cancel();
    tokio::time::sleep(Duration::from_millis(300)).await;
    b.pairing_join(&url, &code, "B").await.unwrap();
    let failed = async {
        loop {
            if let PairingState::Failed { error } = b.pairing() {
                return error;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    };
    let error = tokio::time::timeout(Duration::from_secs(10), failed)
        .await
        .unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
}

async fn ssh_host(client: &Client, mode: SessionMode) -> Host {
    let identity = client
        .library()
        .save_identity(Identity {
            id: Uuid::new_v4(),
            name: "fixture".into(),
            credential: Credential::Password {
                password: PASSWORD.into(),
            },
        })
        .await
        .unwrap();
    let mut draft = draft(Some(identity.id));
    draft.session_mode = mode;
    client.library().save_host(draft).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs scripts/with-openssh.sh"]
async fn the_relay_reaches_only_allowed_hosts() {
    let (data, left) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let allowed = format!("127.0.0.1:{}", common::ssh_port());
    let server = Server::start(data.path(), None, &allowed).await;
    let a = profile(left.path()).await;
    server.first_device(&a, "A").await;
    let host = ssh_host(&a, SessionMode::Relay).await;

    // The desktop itself reviews the host key, then the shell works.
    let id = connect(&a, &host).await;
    let output = run(&a, id, "seq 20000; echo re''layed", "relayed").await;
    assert!(output.contains("19999"));

    // Not on the list, although it is the same computer.
    let mut other = draft(host.identity_id);
    other.address = "localhost".into();
    other.session_mode = SessionMode::Relay;
    let other = a.library().save_host(other).await.unwrap();
    let blocked = open(&a, &other).await;
    let error = failure(settled(&a, blocked).await);
    assert_eq!(error.code, ErrorCode::PermissionDenied);

    // Revoking the device ends the tunnel that is already open.
    let device = server.app.store.devices().await.unwrap()[0].id;
    server.app.revoke(device).await.unwrap();
    let mut state = a.session(id).unwrap().watch();
    let closed = state.wait_for(|s| !matches!(s, SessionState::Connected));
    tokio::time::timeout(Duration::from_secs(10), closed)
        .await
        .unwrap()
        .unwrap();
}

async fn attach(client: &Client, host: &Host, managed: Uuid) -> Uuid {
    let request = OpenRequest {
        source: SessionSource::Host {
            host_id: host.id,
            tmux: None,
            managed: Some(managed),
        },
        cols: 80,
        rows: 24,
    };
    client.open_session(request).await.unwrap().id
}

fn observing(client: &Client, id: Uuid) -> bool {
    let sessions = client.sessions();
    sessions.iter().find(|s| s.id == id).unwrap().observing
}

async fn until(what: &str, check: impl Fn() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out: {what}");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs scripts/with-openssh.sh"]
async fn managed_sessions_move_between_devices() {
    let (data, left, right) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let allowed = format!("127.0.0.1:{}", common::ssh_port());
    let server = Server::start(data.path(), None, &allowed).await;
    let a = profile(left.path()).await;
    let b = profile(right.path()).await;
    server.first_device(&a, "A").await;
    pair(&a, &b, "B").await;

    let host = ssh_host(&a, SessionMode::Managed).await;
    let on_a = connect(&a, &host).await;
    run(
        &a,
        on_a,
        "cd /tmp; export WHERE=mana''ged; echo re''ady",
        "ready",
    )
    .await;
    let info = a.sessions().into_iter().find(|s| s.id == on_a).unwrap();
    let SessionSource::Host {
        managed: Some(managed),
        ..
    } = info.source
    else {
        panic!("no managed id");
    };
    a.sync_now().await.unwrap();
    b.sync_now().await.unwrap();

    // B watches first; only one device types.
    let on_b = attach(&b, &host, managed).await;
    assert!(matches!(settled(&b, on_b).await, SessionState::Connected));
    until("B observes", || observing(&b, on_b)).await;
    assert!(!observing(&a, on_a));
    b.session(on_b)
        .unwrap()
        .write("echo from-observer\n".into())
        .await
        .unwrap();
    b.take_control(on_b).unwrap();
    until("B controls", || !observing(&b, on_b)).await;
    until("A observes", || observing(&a, on_a)).await;

    // A leaves and the shell goes on, with its history.
    a.close_session(on_a);
    let output = run(&b, on_b, "echo $WHERE $PWD en''d", "end").await;
    assert!(output.contains("ready"), "history is replayed");
    assert!(output.contains("managed /tmp end"));
    assert!(!output.contains("from-observer"));

    b.close_session(on_b);
    let left = Duration::from_millis(200);
    tokio::time::sleep(left).await;
    let running = a.managed_sessions().await.unwrap();
    assert_eq!((running.len(), running[0].attached), (1, 0));
    assert!(running[0].expires_in_seconds.unwrap() > 23 * 3600);
    let on_a = attach(&a, &host, managed).await;
    assert!(matches!(settled(&a, on_a).await, SessionState::Connected));
    run(&a, on_a, "echo ba''ck", "back").await;

    // The credential never reaches the server's disk.
    for entry in std::fs::read_dir(data.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        let found = bytes
            .windows(PASSWORD.len())
            .any(|w| w == PASSWORD.as_bytes());
        assert!(!found);
    }

    // The server refuses a host whose key is not the trusted one.
    let known = a.library().known_hosts().await.unwrap().remove(0);
    let mut forged = known.clone();
    forged.public_key =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8g".into();
    a.library().trust_host(forged).await.unwrap();
    let refused = open(&a, &host).await;
    let error = failure(settled(&a, refused).await);
    assert_eq!(error.code, ErrorCode::HostKeyChanged);
    a.library().trust_host(known).await.unwrap();

    // A restart ends it, and that is what the user is told.
    server.stop.cancel();
    drop(server.app);
    let server = Server::start(data.path(), Some(server.address), &allowed).await;
    let mut state = a.session(on_a).unwrap().watch();
    let lost = state.wait_for(|s| matches!(s, SessionState::Disconnected { .. }));
    let lost = tokio::time::timeout(Duration::from_secs(60), lost)
        .await
        .unwrap()
        .unwrap()
        .clone();
    assert_eq!(failure(lost).code, ErrorCode::NotFound);
    assert!(a.managed_sessions().await.unwrap().is_empty());
    drop(server);
}

#[tokio::test(flavor = "multi_thread")]
async fn large_libraries_sync_in_pages() {
    let (data, left, right) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let server = Server::start(data.path(), None, "").await;
    let a = profile(left.path()).await;
    let b = profile(right.path()).await;
    for index in 0..250 {
        a.library()
            .save_snippet(Snippet {
                id: Uuid::new_v4(),
                title: format!("snippet {index}"),
                description: String::new(),
                body: "x".repeat(if index < 60 { 99_000 } else { 100 }),
                tags: vec![],
            })
            .await
            .unwrap();
    }
    server.first_device(&a, "A").await;
    pair(&a, &b, "B").await;
    assert_eq!(b.library().snippets().await.unwrap().len(), 250);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs scripts/with-openssh.sh"]
async fn abandoned_managed_sessions_expire() {
    let (data, left) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let allowed = format!("127.0.0.1:{}", common::ssh_port());
    let server = Server::start_with(data.path(), None, &allowed, |config| {
        config.session_ttl = Duration::from_secs(2);
    })
    .await;
    let a = profile(left.path()).await;
    server.first_device(&a, "A").await;
    let host = ssh_host(&a, SessionMode::Managed).await;
    let id = connect(&a, &host).await;

    // Attached sessions do not expire.
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(a.managed_sessions().await.unwrap().len(), 1);
    a.close_session(id);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert!(a.managed_sessions().await.unwrap().is_empty());

    // Ending one is final and needs no attachment.
    let id = connect(&a, &host).await;
    let managed = a.managed_sessions().await.unwrap()[0].id;
    a.end_managed_session(managed).await.unwrap();
    let mut state = a.session(id).unwrap().watch();
    let ended = state.wait_for(|s| !matches!(s, SessionState::Connected));
    tokio::time::timeout(Duration::from_secs(5), ended)
        .await
        .unwrap()
        .unwrap();
}
