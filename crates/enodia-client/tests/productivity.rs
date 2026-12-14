#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! SFTP, transfers, tmux and OpenSSH import against the disposable server.

mod common;

use std::{path::Path, time::Duration};

use common::*;
use enodia_client::{
    Client, Direction, ImportSelection, OpenRequest, SessionSource, TransferInfo, TransferState,
};
use enodia_core::{
    ErrorCode,
    domain::{Host, SessionMode},
};
use enodia_session::SessionState;
use uuid::Uuid;

async fn ready(directory: &Path, mode: SessionMode) -> (Client, Host, Uuid) {
    let client = profile(directory).await;
    let identity = client
        .add_password("p".into(), secret(PASSWORD))
        .await
        .unwrap();
    let mut draft = draft(Some(identity.id));
    draft.session_mode = mode;
    let host = client.library().save_host(draft).await.unwrap();
    let id = connect(&client, &host).await;
    (client, host, id)
}

async fn finished(client: &Client, count: usize) -> Vec<TransferInfo> {
    for _ in 0..600 {
        let all = client.transfers();
        if all.len() == count
            && all
                .iter()
                .all(|t| !matches!(t.state, TransferState::Queued | TransferState::Running))
        {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("transfers never finished: {:?}", client.transfers());
}

fn code(info: &TransferInfo) -> Option<ErrorCode> {
    match &info.state {
        TransferState::Failed { error } => Some(error.code),
        _ => None,
    }
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn files_round_trip_without_silent_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let (client, host, shell) = ready(dir.path(), SessionMode::Direct).await;
    client.open_files(host.id, None).await.unwrap();
    let home = client.list_files(host.id, None).await.unwrap().path;
    assert_eq!(home, "/home/tester");
    let folder = format!("t{}", Uuid::new_v4().simple());
    let sftp = client.files(host.id).unwrap();
    sftp.create_directory(&home, &folder).await.unwrap();
    assert_eq!(
        sftp.create_directory(&home, &folder)
            .await
            .unwrap_err()
            .code,
        ErrorCode::AlreadyExists
    );
    let base = format!("{home}/{folder}");

    // 64 MiB of non-repeating data, more than every buffer involved.
    let data: Vec<u8> = (0..16 * 1024 * 1024_u32)
        .flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let local = dir.path().join("big çã.bin");
    std::fs::write(&local, &data).unwrap();
    let remote = format!("{base}/big çã.bin");
    let upload = || vec![(local.clone(), remote.clone())];
    client
        .start_transfers(host.id, Direction::Upload, upload())
        .unwrap();
    let done = finished(&client, 1).await;
    assert!(
        matches!(done[0].state, TransferState::Completed),
        "{done:?}"
    );
    assert_eq!(done[0].done, data.len() as u64);

    // The same upload again stops, then replaces with consent.
    std::fs::write(&local, b"second").unwrap();
    client.clear_transfers();
    client
        .start_transfers(host.id, Direction::Upload, upload())
        .unwrap();
    let failed = finished(&client, 1).await;
    assert_eq!(code(&failed[0]), Some(ErrorCode::AlreadyExists));
    let back = dir.path().join("back.bin");
    client
        .start_transfers(
            host.id,
            Direction::Download,
            vec![(back.clone(), remote.clone())],
        )
        .unwrap();
    finished(&client, 2).await;
    assert!(std::fs::read(&back).unwrap() == data);
    client.retry_transfer(failed[0].id, true).unwrap();
    finished(&client, 2).await;
    client.clear_transfers();

    client
        .start_transfers(
            host.id,
            Direction::Download,
            vec![(back.clone(), remote.clone())],
        )
        .unwrap();
    let failed = finished(&client, 1).await;
    assert_eq!(code(&failed[0]), Some(ErrorCode::AlreadyExists));
    client.retry_transfer(failed[0].id, true).unwrap();
    finished(&client, 1).await;
    assert_eq!(std::fs::read(&back).unwrap(), b"second");
    client.clear_transfers();

    // Links are deleted, not followed, and never replaced by an upload.
    run(&client, shell, &format!("mkdir -p {base}/in/deep ~/keep-{folder} && touch {base}/in/deep/x ~/keep-{folder}/y && ln -s ~/keep-{folder} {base}/in/link && ln -s ~/keep-{folder}/y {base}/file && echo do''ne"), "done").await;
    client
        .start_transfers(
            host.id,
            Direction::Upload,
            vec![(local.clone(), format!("{base}/file"))],
        )
        .unwrap();
    let job = finished(&client, 1).await[0].id;
    client.retry_transfer(job, true).unwrap();
    assert_eq!(
        code(&finished(&client, 1).await[0]),
        Some(ErrorCode::Conflict)
    );
    sftp.delete(&base, "in").await.unwrap();
    let kept = client
        .list_files(host.id, Some(&format!("{home}/keep-{folder}")))
        .await
        .unwrap();
    assert_eq!(kept.entries.len(), 1);

    sftp.rename(&base, "file", "renamed").await.unwrap();
    assert!(sftp.rename(&base, "renamed", "big çã.bin").await.is_err());
    assert!(sftp.rename(&base, "renamed", "../escape").await.is_err());
    let denied = sftp.create_directory("/root", "x").await.unwrap_err();
    assert_eq!(denied.code, ErrorCode::PermissionDenied);
    let names: Vec<_> = client
        .list_files(host.id, Some(&base))
        .await
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["big çã.bin", "renamed"], "no temporary files left");
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn cancelled_transfers_clean_up_and_sftp_failure_spares_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let (client, host, shell) = ready(dir.path(), SessionMode::Direct).await;
    client.open_files(host.id, None).await.unwrap();
    let folder = format!("c{}", Uuid::new_v4().simple());
    let base = format!("/home/tester/{folder}");
    run(
        &client,
        shell,
        &format!("mkdir {base}; truncate -s 4G {base}/sparse; echo do''ne"),
        "done",
    )
    .await;
    let target = dir.path().join("downloads");
    std::fs::create_dir(&target).unwrap();
    client
        .start_transfers(
            host.id,
            Direction::Download,
            vec![(target.join("sparse"), format!("{base}/sparse"))],
        )
        .unwrap();
    let mut events = client.transfer_events();
    let id = loop {
        let info = events.recv().await.unwrap();
        if info.done > 0 {
            break info.id;
        }
    };
    client.cancel_transfer(id).unwrap();
    assert!(matches!(
        finished(&client, 1).await[0].state,
        TransferState::Cancelled
    ));
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);

    run(
        &client,
        shell,
        "pkill -P $PPID -f internal-sftp; echo kil''led",
        "killed",
    )
    .await;
    let failure = async {
        while client.list_files(host.id, None).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), failure)
        .await
        .expect("SFTP should have ended");
    run(&client, shell, "echo ali''ve", "alive").await;
    client.close_files(host.id);
    client.open_files(host.id, None).await.unwrap();
    client.list_files(host.id, None).await.unwrap();
}

#[tokio::test]
#[ignore = "needs the OpenSSH fixture"]
async fn tmux_sessions_outlive_the_client() {
    let dir = tempfile::tempdir().unwrap();
    let (client, host, id) = ready(dir.path(), SessionMode::Tmux).await;
    let source = client.sessions()[0].source.clone();
    let SessionSource::Host {
        tmux: Some(name), ..
    } = source.clone()
    else {
        panic!("no tmux name");
    };
    run(&client, id, "MARK=sur''vived; echo re''ady", "ready").await;
    client.close_session(id);
    let listed = client.tmux_sessions(host.id, None).await.unwrap();
    assert!(listed.iter().any(|s| s.name == name));

    let open = |source: SessionSource| OpenRequest {
        source,
        cols: 80,
        rows: 24,
    };
    let again = client.open_session(open(source.clone())).await.unwrap().id;
    assert!(matches!(
        settled(&client, again).await,
        SessionState::Connected
    ));
    run(&client, again, "echo [$MARK]", "[survived]").await;
    client.close_session(again);

    client.end_tmux_session(host.id, &name).await.unwrap();
    let gone = client.open_session(open(source)).await.unwrap().id;
    let error = failure(settled(&client, gone).await);
    assert_eq!(
        error.code,
        ErrorCode::NotFound,
        "never a silent new session"
    );
    reconnect(&client, gone).await;
    assert!(matches!(
        settled(&client, gone).await,
        SessionState::Connected
    ));
    run(&client, gone, "echo fre''sh", "fresh").await;
    client.close_session(gone);
    client.end_tmux_session(host.id, &name).await.unwrap();

    let forged = SessionSource::Host {
        host_id: host.id,
        tmux: Some("x; touch /tmp/pwned".into()),
        managed: None,
    };
    assert!(client.open_session(open(forged)).await.is_err());
}

#[tokio::test]
async fn openssh_import_is_selective_and_stores_keys_in_the_vault() {
    let dir = tempfile::tempdir().unwrap();
    let client = profile(&dir.path().join("profile")).await;
    let ssh = dir.path().join(".ssh");
    std::fs::create_dir(&ssh).unwrap();
    let key = client.generate_key("source".into()).await.unwrap();
    let pem = client
        .export_private_key(key.id, Some(secret(MASTER)))
        .await
        .unwrap();
    client.library().delete_identity(key.id).await.unwrap();
    std::fs::write(ssh.join("id"), pem.as_bytes()).unwrap();
    let config = "Include extra\nHost web web2\n IdentityFile ~/.ssh/id\nHost bad\n HostName 'a b'\nHost gone\n IdentityFile missing\n";
    std::fs::write(ssh.join("config"), config).unwrap();
    std::fs::write(ssh.join("extra"), "Host other\n User root\n").unwrap();
    std::fs::write(
        ssh.join("known_hosts"),
        format!("web {}\n", key.public_key.unwrap()),
    )
    .unwrap();

    let preview = client
        .preview_openssh(ssh.join("config"), dir.path().into(), false)
        .await
        .unwrap();
    assert_eq!(preview.hosts.len(), 4);
    assert_eq!(preview.includes, ["extra"]);
    assert!(preview.has_known_hosts);
    assert!(preview.hosts[2].problem.is_some());
    assert_eq!(
        client.preview_openssh_includes().await.unwrap().hosts.len(),
        5
    );

    let select = |names: &[&str]| ImportSelection {
        aliases: names.iter().map(ToString::to_string).collect(),
        default_username: "me".into(),
        keys: true,
        known_hosts: true,
    };
    assert!(
        client
            .import_openssh(select(&["web", "bad"]))
            .await
            .is_err()
    );
    assert!(
        client.library().hosts().await.unwrap().is_empty(),
        "all or nothing"
    );
    let report = client
        .import_openssh(select(&["web", "web2", "gone"]))
        .await
        .unwrap();
    assert_eq!((report.hosts, report.keys, report.known_hosts), (3, 1, 1));
    assert_eq!(report.skipped_keys.len(), 1);
    let hosts = client.library().hosts().await.unwrap();
    assert!(hosts[0].identity_id.is_some());
    assert_eq!(hosts[0].identity_id, hosts[1].identity_id);
    assert_eq!(hosts[2].username, "me");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs scripts/with-openssh.sh"]
async fn metrics_use_the_open_connection_and_leave_the_terminal_alone() {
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
    let error = client.host_metrics(host.id).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Disconnected);

    let session = connect(&client, &host).await;
    let first = client.host_metrics(host.id).await.unwrap();
    assert!(first.metrics.cpu_percent.is_none());
    assert!(first.ssh_rtt_ms.unwrap() > 0.0);
    let memory = first.metrics.memory.unwrap();
    assert!(memory.used > 0 && memory.used < memory.total);
    assert!(first.metrics.uptime_seconds.unwrap() > 0);
    assert_eq!(first.metrics.disks[0].mount, "/");
    // Too soon: the same reading again.
    let again = client.host_metrics(host.id).await.unwrap();
    assert_eq!(again.metrics, first.metrics);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let second = client.host_metrics(host.id).await.unwrap();
    let busy = second.metrics.cpu_percent.unwrap();
    assert!((0.0..=100.0).contains(&busy));
    // The host itself says the same.
    let command = "echo =$(awk '/^MemTotal/{print $2*1024}' /proc/meminfo)+$(df -Pk / | awk 'NR==2{print $2*1024}')=";
    let root = second.metrics.disks[0].usage.total;
    let expected = format!("={}+{root}=", memory.total);
    run(&client, session, command, &expected).await;
    // Nothing of it was typed into the shell.
    let output = run(&client, session, "echo only-$((40+2))", "only-42").await;
    assert!(!output.contains("@memory"), "{output}");

    client.close_session(session);
    for _ in 0..100 {
        if client.host_metrics(host.id).await.is_err() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("metrics must not keep a connection open");
}
