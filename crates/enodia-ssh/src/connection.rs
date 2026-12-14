use std::{
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use bytes::Bytes;
use enodia_core::{
    Error, ErrorCode, Result,
    error::HostKeyDetails,
    ports::{TRANSPORT_QUEUE, TerminalTransport, TransportEvent, TransportInput},
};
use russh::{
    ChannelMsg, Disconnect, MethodKind, Preferred,
    client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse},
    keys::{Algorithm, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::mpsc,
};
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

use crate::keys;

pub type ChannelStream = russh::ChannelStream<client::Msg>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub address: String,
    pub port: u16,
    pub username: String,
}

pub enum Auth {
    /// Nothing saved. Verifies the host, then asks the user for a password.
    Missing,
    Password(Zeroizing<String>),
    Key {
        private_key: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Connecting,
    VerifyingHost,
    Authenticating,
}

pub struct ConnectOptions {
    pub target: Target,
    /// Public key (OpenSSH format) the user trusts for this endpoint. Without
    /// one the connection always ends before authentication.
    pub trusted_key: Option<String>,
    pub auth: Auth,
    pub timeout: Duration,
    pub cancel: CancellationToken,
    pub on_stage: Box<dyn Fn(Stage) + Send + Sync>,
}

#[derive(Default)]
struct Verdict {
    presented: Option<PublicKey>,
}

struct Verifier {
    trusted: Option<PublicKey>,
    verdict: Arc<Mutex<Verdict>>,
}

impl client::Handler for Verifier {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        presented: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        // Certificates are never advertised, so a plain key is the only
        // legitimate case.
        let PublicKeyOrCertificate::PublicKey { key, .. } = presented else {
            return Ok(false);
        };
        let trusted = self
            .trusted
            .as_ref()
            .is_some_and(|known| known.key_data() == key.key_data());
        if let Ok(mut verdict) = self.verdict.lock() {
            verdict.presented = Some(key.clone());
        }
        Ok(trusted)
    }
}

/// An authenticated connection. It stays open while any clone, shell or
/// channel holds it, and closes when the last one is dropped.
#[derive(Clone)]
pub struct SshConnection {
    handle: Arc<Handle<Verifier>>,
}

/// Finds a live connection without keeping it open.
#[derive(Clone)]
pub struct WeakConnection(Weak<Handle<Verifier>>);

impl WeakConnection {
    pub fn upgrade(&self) -> Option<SshConnection> {
        let handle = self.0.upgrade()?;
        (!handle.is_closed()).then_some(SshConnection { handle })
    }
}

pub struct ExecOutput {
    pub stdout: Vec<u8>,
    pub exit_code: Option<u32>,
}

fn preferred(trusted: Option<&PublicKey>) -> Preferred {
    // RSA with SHA-1 (`hash: None`) is not offered.
    let mut algorithms: Vec<Algorithm> = Preferred::DEFAULT
        .key
        .iter()
        .filter(|a| !matches!(a, Algorithm::Rsa { hash: None }))
        .cloned()
        .collect();
    // Ask first for the type already trusted, otherwise a server that gains a
    // second host key would look as if its identity had changed.
    if let Some(known) = trusted {
        let same = |a: &Algorithm| match (a, known.algorithm()) {
            (Algorithm::Rsa { .. }, Algorithm::Rsa { .. }) => true,
            (a, b) => *a == b,
        };
        algorithms.sort_by_key(|a| !same(a));
    }
    Preferred {
        key: algorithms.into(),
        ..Preferred::DEFAULT
    }
}

fn unreachable() -> Error {
    Error::new(ErrorCode::Unreachable, "Could not reach the host.")
}

fn dropped() -> Error {
    Error::new(ErrorCode::Disconnected, "The connection was lost.")
}

impl SshConnection {
    /// Opens a TCP connection to the target and authenticates over it.
    pub async fn connect(options: ConnectOptions) -> Result<Self> {
        (options.on_stage)(Stage::Connecting);
        let address = (options.target.address.clone(), options.target.port);
        let dial = tokio::time::timeout(options.timeout, tokio::net::TcpStream::connect(address));
        let stream = tokio::select! {
            () = options.cancel.cancelled() => return Err(Error::cancelled()),
            stream = dial => stream
                .map_err(|_| Error::new(ErrorCode::Timeout, "The host did not answer in time."))?
                .map_err(|error| match error.kind() {
                    std::io::ErrorKind::ConnectionRefused => {
                        Error::new(ErrorCode::Unreachable, "The host refused the connection.")
                    }
                    _ => unreachable(),
                })?,
        };
        stream.set_nodelay(true).ok();
        Self::connect_over(stream, options).await
    }

    /// Authenticates over an existing byte stream, such as a relay tunnel.
    /// Host verification is identical to a direct connection.
    pub async fn connect_over<S>(stream: S, options: ConnectOptions) -> Result<Self>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let cancel = options.cancel.clone();
        let timeout = options.timeout;
        tokio::select! {
            () = cancel.cancelled() => Err(Error::cancelled()),
            result = tokio::time::timeout(timeout, Self::handshake(stream, options)) => {
                result.unwrap_or_else(|_| {
                    Err(Error::new(ErrorCode::Timeout, "The host did not answer in time."))
                })
            }
        }
    }

    async fn handshake<S>(stream: S, options: ConnectOptions) -> Result<Self>
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let trusted = options
            .trusted_key
            .as_deref()
            .map(PublicKey::from_openssh)
            .transpose()
            .map_err(|_| Error::storage("The trusted key for this host could not be read."))?;
        let config = client::Config {
            preferred: preferred(trusted.as_ref()),
            keepalive_interval: Some(Duration::from_secs(20)),
            keepalive_max: 3,
            nodelay: true,
            ..Default::default()
        };
        let verdict = Arc::new(Mutex::new(Verdict::default()));
        (options.on_stage)(Stage::VerifyingHost);
        let verifier = Verifier {
            trusted: trusted.clone(),
            verdict: verdict.clone(),
        };
        let mut handle = match client::connect_stream(Arc::new(config), stream, verifier).await {
            Ok(handle) => handle,
            Err(error) => {
                let presented = verdict.lock().ok().and_then(|mut v| v.presented.take());
                return Err(match (error, presented) {
                    (russh::Error::UnknownKey, Some(key)) => {
                        untrusted(&options.target, &key, trusted.as_ref())
                    }
                    (russh::Error::NoCommonAlgo { .. }, _) => Error::new(
                        ErrorCode::Unsupported,
                        "The host only offers algorithms that Enodia does not support.",
                    ),
                    _ => dropped(),
                });
            }
        };
        (options.on_stage)(Stage::Authenticating);
        authenticate(&mut handle, &options.target.username, options.auth).await?;
        Ok(Self {
            handle: Arc::new(handle),
        })
    }

    pub fn is_closed(&self) -> bool {
        self.handle.is_closed()
    }

    pub fn downgrade(&self) -> WeakConnection {
        WeakConnection(Arc::downgrade(&self.handle))
    }

    pub async fn disconnect(&self) {
        let _ = self
            .handle
            .disconnect(Disconnect::ByApplication, "", "en")
            .await;
    }

    /// Interactive shell, or `command` under a PTY when given. `command` must
    /// be built from fixed text, never from untrusted input.
    pub async fn open_shell(
        &self,
        cols: u16,
        rows: u16,
        command: Option<&str>,
    ) -> Result<TerminalTransport> {
        let mut channel = self
            .handle
            .channel_open_session()
            .await
            .map_err(|_| dropped())?;
        channel
            .request_pty(true, "xterm-256color", cols.into(), rows.into(), 0, 0, &[])
            .await
            .map_err(|_| dropped())?;
        expect_success(&mut channel, "The host refused to open a terminal.").await?;
        match command {
            Some(command) => channel.exec(true, command).await,
            None => channel.request_shell(true).await,
        }
        .map_err(|_| dropped())?;
        expect_success(&mut channel, "The host refused to start a shell.").await?;

        let (input, commands) = mpsc::channel(TRANSPORT_QUEUE);
        let (events, output) = mpsc::channel(TRANSPORT_QUEUE);
        tokio::spawn(pump(self.clone(), channel, commands, events));
        Ok(TerminalTransport { input, output })
    }

    /// Runs a fixed command and collects at most `limit` bytes of output.
    pub async fn exec(&self, command: &str, limit: usize, timeout: Duration) -> Result<ExecOutput> {
        let run = async {
            let mut channel = self
                .handle
                .channel_open_session()
                .await
                .map_err(|_| dropped())?;
            channel.exec(true, command).await.map_err(|_| dropped())?;
            let mut out = ExecOutput {
                stdout: Vec::new(),
                exit_code: None,
            };
            while let Some(message) = channel.wait().await {
                match message {
                    ChannelMsg::Data { data } => {
                        if out.stdout.len() + data.len() > limit {
                            return Err(Error::new(
                                ErrorCode::LimitExceeded,
                                "The host sent more data than expected.",
                            ));
                        }
                        out.stdout.extend_from_slice(&data);
                    }
                    ChannelMsg::ExitStatus { exit_status } => out.exit_code = Some(exit_status),
                    ChannelMsg::Failure => {
                        return Err(Error::new(
                            ErrorCode::Unsupported,
                            "The host does not allow running commands.",
                        ));
                    }
                    _ => {}
                }
            }
            Ok(out)
        };
        tokio::time::timeout(timeout, run)
            .await
            .map_err(|_| Error::new(ErrorCode::Timeout, "The host did not answer in time."))?
    }

    /// Byte stream of a subsystem such as `sftp`.
    pub async fn open_subsystem(&self, name: &str) -> Result<ChannelStream> {
        let mut channel = self
            .handle
            .channel_open_session()
            .await
            .map_err(|_| dropped())?;
        channel
            .request_subsystem(true, name)
            .await
            .map_err(|_| dropped())?;
        expect_success(&mut channel, "The host does not offer this service.").await?;
        Ok(channel.into_stream())
    }

    /// Round-trip time of an SSH request, not of an ICMP echo.
    pub async fn round_trip(&self, timeout: Duration) -> Result<Duration> {
        let started = Instant::now();
        tokio::time::timeout(timeout, self.handle.send_ping())
            .await
            .map_err(|_| Error::new(ErrorCode::Timeout, "The host did not answer in time."))?
            .map_err(|_| dropped())?;
        Ok(started.elapsed())
    }
}

fn untrusted(target: &Target, key: &PublicKey, trusted: Option<&PublicKey>) -> Error {
    let (code, message) = if trusted.is_some() {
        (
            ErrorCode::HostKeyChanged,
            "Host identity changed. Verify the new fingerprint before connecting.",
        )
    } else {
        (
            ErrorCode::HostKeyUnknown,
            "The identity of this host is not known yet.",
        )
    };
    Error {
        host_key: Some(Box::new(HostKeyDetails {
            address: target.address.clone(),
            port: target.port,
            algorithm: key.algorithm().to_string(),
            fingerprint: keys::fingerprint(key),
            public_key: key.to_openssh().unwrap_or_default(),
            previous_fingerprint: trusted.map(keys::fingerprint),
        })),
        ..Error::new(code, message)
    }
}

async fn expect_success(channel: &mut russh::Channel<client::Msg>, refusal: &str) -> Result<()> {
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Success => return Ok(()),
            ChannelMsg::Failure => return Err(Error::new(ErrorCode::Unsupported, refusal)),
            ChannelMsg::Close | ChannelMsg::Eof => break,
            _ => {}
        }
    }
    Err(dropped())
}

async fn authenticate(handle: &mut Handle<Verifier>, user: &str, auth: Auth) -> Result<()> {
    let refused = || {
        Error::new(
            ErrorCode::AuthenticationFailed,
            "The host rejected these credentials.",
        )
    };
    let result = match &auth {
        Auth::Missing => {
            return Err(Error::new(
                ErrorCode::CredentialRequired,
                "Enter the password for this host.",
            ));
        }
        Auth::Password(password) => {
            let result = handle
                .authenticate_password(user, password.as_str())
                .await
                .map_err(|_| dropped())?;
            match result {
                // Many PAM servers only take passwords through prompts.
                AuthResult::Failure {
                    ref remaining_methods,
                    ..
                } if !remaining_methods.contains(&MethodKind::Password)
                    && remaining_methods.contains(&MethodKind::KeyboardInteractive) =>
                {
                    return answer_prompts(handle, user, password).await;
                }
                other => other,
            }
        }
        Auth::Key {
            private_key,
            passphrase,
        } => {
            let key = keys::decode(private_key, passphrase.as_ref().map(|p| p.as_str()))?;
            let hash = handle
                .best_supported_rsa_hash()
                .await
                .map_err(|_| dropped())?
                .flatten()
                // Never fall back to SHA-1 when the server does not say.
                .or(Some(russh::keys::HashAlg::Sha256));
            handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await
                .map_err(|_| dropped())?
        }
    };
    match result {
        AuthResult::Success => Ok(()),
        AuthResult::Failure {
            partial_success: true,
            ..
        } => Err(Error::new(
            ErrorCode::Unsupported,
            "The host requires a second authentication factor, which is not supported yet.",
        )),
        AuthResult::Failure { .. } => Err(refused()),
    }
}

async fn answer_prompts(
    handle: &mut Handle<Verifier>,
    user: &str,
    password: &Zeroizing<String>,
) -> Result<()> {
    let mut reply = handle
        .authenticate_keyboard_interactive_start(user, None)
        .await
        .map_err(|_| dropped())?;
    // One hidden prompt is a password; anything else is another factor.
    for _ in 0..3 {
        let answers = match &reply {
            KeyboardInteractiveAuthResponse::Success => return Ok(()),
            KeyboardInteractiveAuthResponse::Failure { .. } => break,
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => match prompts.len() {
                0 => Vec::new(),
                1 if !prompts[0].echo => vec![password.to_string()],
                _ => {
                    return Err(Error::new(
                        ErrorCode::Unsupported,
                        "The host asks for something other than a password, which is not supported yet.",
                    ));
                }
            },
        };
        reply = handle
            .authenticate_keyboard_interactive_respond(answers)
            .await
            .map_err(|_| dropped())?;
    }
    match reply {
        KeyboardInteractiveAuthResponse::Success => Ok(()),
        _ => Err(Error::new(
            ErrorCode::AuthenticationFailed,
            "The host rejected these credentials.",
        )),
    }
}

/// Moves bytes between the SSH channel and the bounded transport queues.
/// Output and input run independently so a full queue on one side never
/// blocks the other.
async fn pump(
    connection: SshConnection,
    channel: russh::Channel<client::Msg>,
    mut commands: mpsc::Receiver<TransportInput>,
    events: mpsc::Sender<TransportEvent>,
) {
    let (mut reader, writer) = channel.split();
    let input = async {
        while let Some(command) = commands.recv().await {
            let sent = match command {
                TransportInput::Data(data) => writer.data_bytes(data).await,
                TransportInput::Resize { cols, rows } => {
                    writer.window_change(cols.into(), rows.into(), 0, 0).await
                }
                TransportInput::Close => break,
            };
            if sent.is_err() {
                // The reader reports why; wait for it.
                std::future::pending::<()>().await;
            }
        }
        let _ = writer.eof().await;
        let _ = writer.close().await;
    };
    let output = async {
        let mut exit_code = None;
        let mut finished = false;
        while let Some(message) = reader.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    for chunk in chunks(data) {
                        if events.send(TransportEvent::Data(chunk)).await.is_err() {
                            return;
                        }
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    exit_code = Some(exit_status);
                    finished = true;
                }
                ChannelMsg::ExitSignal { .. } => finished = true,
                ChannelMsg::Close => {
                    finished = true;
                    break;
                }
                _ => {}
            }
        }
        let error = (!finished).then(dropped);
        let _ = events
            .send(TransportEvent::Closed { exit_code, error })
            .await;
    };
    tokio::select! {
        () = input => {
            let _ = events.try_send(TransportEvent::Closed { exit_code: None, error: None });
        }
        () = output => {}
    }
    drop(connection);
}

fn chunks(mut data: Bytes) -> impl Iterator<Item = Bytes> {
    const MAX: usize = 32 * 1024;
    std::iter::from_fn(move || (!data.is_empty()).then(|| data.split_to(data.len().min(MAX))))
}
