#![allow(clippy::unwrap_used, clippy::panic)]
//! Runs against a disposable OpenSSH server:
//! `scripts/with-openssh.sh cargo test -- --include-ignored`

mod common;

use common::*;
use enodia_core::{
    ErrorCode,
    domain::{HostDraft, KnownHost},
};
use enodia_session::{SessionState, Size};

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn unknown_host_is_reviewed_before_any_password_is_asked() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let host = client.library().save_host(draft(None)).await.unwrap();

    let id = open(&client, &host).await;
    let error = wait_failure(&client, id, ErrorCode::HostKeyUnknown).await;
    let details = *error.host_key.unwrap();
    assert!(details.fingerprint.starts_with("SHA256:"));

    let mut forged = details.clone();
    forged.fingerprint = "SHA256:forged".into();
    assert!(client.trust_host(forged).await.is_err());

    client.trust_host(details).await.unwrap();
    reconnect(&client, id).await;
    wait_failure(&client, id, ErrorCode::CredentialRequired).await;
    client
        .authenticate_session(id, secret("wrong"), false)
        .await
        .unwrap();
    wait_failure(&client, id, ErrorCode::AuthenticationFailed).await;
    client
        .authenticate_session(id, secret(PASSWORD), true)
        .await
        .unwrap();
    wait_connected(&client, id).await;
    // The saved identity is used by the next session without a prompt.
    connect(&client, &client.library().host(host.id).await.unwrap()).await;
}

async fn wait_failure(
    client: &enodia_client::Client,
    id: uuid::Uuid,
    code: ErrorCode,
) -> enodia_core::Error {
    let mut state = client.session(id).unwrap().watch();
    let wait = state.wait_for(
        |s| matches!(s, SessionState::Disconnected { error: Some(e), .. } if e.code == code),
    );
    let state = tokio::time::timeout(std::time::Duration::from_secs(30), wait).await;
    failure(
        state
            .unwrap_or_else(|_| panic!("never failed with {code:?}"))
            .unwrap()
            .clone(),
    )
}

async fn wait_connected(client: &enodia_client::Client, id: uuid::Uuid) {
    let mut state = client.session(id).unwrap().watch();
    let wait = state.wait_for(|s| matches!(s, SessionState::Connected));
    tokio::time::timeout(std::time::Duration::from_secs(30), wait)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn changed_host_key_blocks_before_authentication() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let identity = client
        .add_password("p".into(), secret(PASSWORD))
        .await
        .unwrap();
    let host = client
        .library()
        .save_host(draft(Some(identity.id)))
        .await
        .unwrap();
    let other = enodia_ssh::keys::generate("other").unwrap();
    let enodia_core::domain::Credential::Key {
        public_key,
        fingerprint,
        algorithm,
        ..
    } = &other
    else {
        panic!()
    };
    client
        .library()
        .trust_host(KnownHost {
            id: uuid::Uuid::nil(),
            address: host.address.clone(),
            port: host.port,
            algorithm: algorithm.clone(),
            fingerprint: fingerprint.clone(),
            public_key: public_key.clone(),
        })
        .await
        .unwrap();

    let id = open(&client, &host).await;
    let error = failure(settled(&client, id).await);
    assert_eq!(error.code, ErrorCode::HostKeyChanged);
    let mut details = *error.host_key.unwrap();
    assert_eq!(details.previous_fingerprint.as_ref(), Some(fingerprint));
    // Replacing needs the reviewed fingerprint.
    let reviewed = details.previous_fingerprint.take();
    assert!(client.trust_host(details.clone()).await.is_err());
    details.previous_fingerprint = reviewed;
    client.trust_host(details).await.unwrap();
    connect(&client, &host).await;
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn key_login_resize_unicode_interrupt_and_burst() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let pem = std::fs::read_to_string(std::env::var("ENODIA_TEST_SSH_KEY").unwrap()).unwrap();
    let key = client
        .import_key("k".into(), secret(&pem), None)
        .await
        .unwrap();
    let host = client
        .library()
        .save_host(draft(Some(key.id)))
        .await
        .unwrap();
    let id = connect(&client, &host).await;

    client
        .session(id)
        .unwrap()
        .resize(Size {
            cols: 132,
            rows: 43,
        })
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let text = run(
        &client,
        id,
        "stty size; printf '\\033[31mçé漢\\033[0m\\n'",
        "漢\x1b[0m",
    )
    .await;
    assert!(text.contains("43 132"), "{text}");

    let session = client.session(id).unwrap();
    session.write("sleep 60\n".into()).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    session.write("\x03".into()).await.unwrap();
    run(&client, id, "echo ok$((40+2))", "ok42").await;

    // 8 MB through a 2 MiB buffer: backpressure must keep every byte.
    let text = run(&client, id, "seq -w 1 1000000; echo fi''n", "fin\r\n").await;
    let expected: String = (1..=1_000_000).map(|n| format!("{n:07}\r\n")).collect();
    // The shell decides what it prints right before the first line.
    let start = text.find("0000001").unwrap_or_default();
    let same = text[start..]
        .bytes()
        .zip(expected.bytes())
        .take_while(|(got, want)| got == want)
        .count();
    let around = String::from_utf8_lossy(
        &text.as_bytes()[(start + same).saturating_sub(200)..(start + same + 40).min(text.len())],
    );
    assert_eq!(same, expected.len(), "differs after {around:?}");
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn generated_key_is_refused_until_authorised_and_sessions_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let password = client
        .add_password("p".into(), secret(PASSWORD))
        .await
        .unwrap();
    let host = client
        .library()
        .save_host(draft(Some(password.id)))
        .await
        .unwrap();
    let (a, b) = (connect(&client, &host).await, connect(&client, &host).await);

    let key = client.generate_key("gen".into()).await.unwrap();
    let key_host = HostDraft {
        name: "key".into(),
        ..draft(Some(key.id))
    };
    let key_host = client.library().save_host(key_host).await.unwrap();
    let c = open(&client, &key_host).await;
    assert_eq!(
        failure(settled(&client, c).await).code,
        ErrorCode::AuthenticationFailed
    );
    let install = format!(
        "echo '{}' >> ~/.ssh/authorized_keys; echo do''ne",
        key.public_key.unwrap()
    );
    run(&client, a, &install, "done\r\n").await;
    client.close_session(a);
    reconnect(&client, c).await;
    wait_connected(&client, c).await;
    run(&client, b, "echo still$((1+1))", "still2").await;

    let exit = client.session(b).unwrap();
    exit.write("exit 3\n".into()).await.unwrap();
    let mut state = exit.watch();
    let ended = state
        .wait_for(|s| matches!(s, SessionState::Disconnected { .. }))
        .await
        .unwrap()
        .clone();
    assert!(
        matches!(
            ended,
            SessionState::Disconnected {
                exit_code: Some(3),
                error: None
            }
        ),
        "{ended:?}"
    );
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn a_test_connects_without_saving_or_trusting_anything() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let identity = client
        .add_password("p".into(), secret(PASSWORD))
        .await
        .unwrap();
    let unknown = client
        .test_host(draft(Some(identity.id)))
        .await
        .unwrap_err();
    assert_eq!(unknown.code, ErrorCode::HostKeyUnknown);
    assert!(client.library().known_hosts().await.unwrap().is_empty());
    client.trust_host(*unknown.host_key.unwrap()).await.unwrap();

    let asks = client.test_host(draft(None)).await.unwrap_err();
    assert_eq!(asks.code, ErrorCode::CredentialRequired);
    client.test_host(draft(Some(identity.id))).await.unwrap();
    assert!(client.library().hosts().await.unwrap().is_empty());
    assert!(client.last_connected().await.unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn only_saved_hosts_remember_their_last_connection() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(dir.path()).await;
    let host = client
        .unsaved_host("tester".into(), "127.0.0.1".into(), ssh_port())
        .unwrap();
    let id = open(&client, &host).await;
    let error = wait_failure(&client, id, ErrorCode::HostKeyUnknown).await;
    client.trust_host(*error.host_key.unwrap()).await.unwrap();
    client
        .authenticate_session(id, secret(PASSWORD), false)
        .await
        .unwrap();
    wait_connected(&client, id).await;
    assert!(client.library().hosts().await.unwrap().is_empty());
    assert!(client.last_connected().await.unwrap().is_empty());

    let identity = client
        .add_password("p".into(), secret(PASSWORD))
        .await
        .unwrap();
    let saved = draft(Some(identity.id));
    let saved = client.library().save_host(saved).await.unwrap();
    let id = open(&client, &saved).await;
    wait_connected(&client, id).await;
    let times = client.last_connected().await.unwrap();
    assert_eq!(times.keys().collect::<Vec<_>>(), [&saved.id]);
    client.lock_vault();
    assert!(client.last_connected().await.is_err());
}
