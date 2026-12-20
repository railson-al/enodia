use std::{
    sync::{Mutex, PoisonError, Weak},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Credential, Host, HostDraft, SessionMode},
    error::HostKeyDetails,
    ports::TerminalTransport,
};
use enodia_session::{Connector, Progress, SessionState, Size};
use enodia_ssh::{Auth, ConnectOptions, SshConnection, Stage, Target};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Client, ClientEvent, Inner, tmux::TmuxTarget};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

fn report(progress: &Progress, stage: Stage) {
    progress.report(match stage {
        Stage::Connecting => SessionState::Connecting,
        Stage::VerifyingHost => SessionState::VerifyingHost,
        Stage::Authenticating => SessionState::Authenticating,
    });
}

/// Opens terminals on a saved host. Reads the host again on every attempt, so
/// edits and newly trusted keys apply to the next connection.
pub(crate) struct HostConnector {
    /// Weak, because the client owns the session that owns this connector.
    pub client: Weak<Inner>,
    pub host_id: Uuid,
    pub tmux: Option<TmuxTarget>,
    /// Password typed for this session only. Never stored.
    pub password: Mutex<Option<Zeroizing<String>>>,
}

#[async_trait]
impl Connector for HostConnector {
    async fn connect(
        &self,
        size: Size,
        progress: Progress,
        cancel: CancellationToken,
    ) -> Result<TerminalTransport> {
        let inner = self.client.upgrade().ok_or_else(Error::cancelled)?;
        let client = Client { inner };
        let host = client.host(self.host_id).await?;
        let typed = self
            .password
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let on_stage = Box::new(move |stage| report(&progress, stage));
        let connection = client.dial(&host, typed, cancel, on_stage).await?;
        match &self.tmux {
            Some(tmux) => tmux.open(&connection, size).await,
            None => connection.open_shell(size.cols, size.rows, None).await,
        }
    }
}

fn target(host: &Host) -> Target {
    Target {
        address: host.address.clone(),
        port: host.port,
        username: host.username.clone(),
    }
}

pub(crate) struct LocalConnector {
    pub shell: String,
}

#[async_trait]
impl Connector for LocalConnector {
    async fn connect(
        &self,
        size: Size,
        _: Progress,
        _: CancellationToken,
    ) -> Result<TerminalTransport> {
        enodia_terminal::open(Some(&self.shell), size.cols, size.rows)
    }
}

impl Client {
    /// Connects to a host and remembers the connection for other features.
    pub(crate) async fn dial(
        &self,
        host: &Host,
        typed_password: Option<Zeroizing<String>>,
        cancel: CancellationToken,
        on_stage: Box<dyn Fn(Stage) + Send + Sync>,
    ) -> Result<SshConnection> {
        let connection = self.reach(host, typed_password, cancel, on_stage).await?;
        self.inner
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(host.id, (target(host), connection.downgrade()));
        self.remember_connected(host.id).await;
        Ok(connection)
    }

    async fn reach(
        &self,
        host: &Host,
        typed_password: Option<Zeroizing<String>>,
        cancel: CancellationToken,
        on_stage: Box<dyn Fn(Stage) + Send + Sync>,
    ) -> Result<SshConnection> {
        let options = ConnectOptions {
            target: target(host),
            trusted_key: self
                .library()
                .known_host(&host.address, host.port)
                .await?
                .map(|known| known.public_key),
            auth: self.credentials(host, typed_password).await?,
            timeout: CONNECT_TIMEOUT,
            cancel,
            on_stage,
        };
        if host.session_mode == SessionMode::Relay {
            let cancel = options.cancel.clone();
            let tunnel = async { self.server().await?.relay(&host.address, host.port).await };
            let stream = tokio::select! {
                () = cancel.cancelled() => return Err(Error::cancelled()),
                stream = tunnel => stream?,
            };
            SshConnection::connect_over(stream, options).await
        } else {
            SshConnection::connect(options).await
        }
    }

    /// Signs in with unsaved settings and leaves again. Fails like a session
    /// does: an unknown host key is reported, never accepted.
    pub async fn test_host(&self, draft: HostDraft) -> Result<Duration> {
        let host = draft.validate(0)?;
        if host.session_mode == SessionMode::Managed {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Your server opens this connection, so it cannot be tested from here.",
            ));
        }
        let started = Instant::now();
        self.reach(&host, None, CancellationToken::new(), Box::new(|_| {}))
            .await?;
        Ok(started.elapsed())
    }

    /// The connection that is open to the host, if any.
    pub(crate) async fn live_connection(&self, host_id: Uuid) -> Result<Option<SshConnection>> {
        let host = self.host(host_id).await?;
        Ok(self
            .inner
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&host_id)
            // An edited host must not reuse a connection to the old address.
            .filter(|(to, _)| *to == target(&host))
            .and_then(|(_, connection)| connection.upgrade()))
    }

    /// A live connection to the host, or a new one. Fails like a session does,
    /// including when the host key needs review.
    pub(crate) async fn connection(
        &self,
        host_id: Uuid,
        password: Option<Zeroizing<String>>,
    ) -> Result<SshConnection> {
        if let Some(connection) = self.live_connection(host_id).await? {
            return Ok(connection);
        }
        let host = self.host(host_id).await?;
        self.dial(&host, password, CancellationToken::new(), Box::new(|_| {}))
            .await
    }

    async fn credentials(&self, host: &Host, typed: Option<Zeroizing<String>>) -> Result<Auth> {
        if let Some(password) = typed {
            return Ok(Auth::Password(password));
        }
        let Some(id) = host.identity_id else {
            return Ok(Auth::Missing);
        };
        Ok(match &self.library().identity(id).await?.credential {
            Credential::Password { password } => Auth::Password(Zeroizing::new(password.clone())),
            Credential::Key {
                private_key,
                passphrase,
                ..
            } => Auth::Key {
                private_key: Zeroizing::new(private_key.clone()),
                passphrase: passphrase.clone().map(Zeroizing::new),
            },
        })
    }

    /// Trusts a host key the user reviewed. Replacing a different key needs
    /// the fingerprint being replaced, so a stale dialog cannot do it.
    pub async fn trust_host(&self, details: HostKeyDetails) -> Result<()> {
        let current = self
            .library()
            .known_host(&details.address, details.port)
            .await?;
        let replaces_reviewed_key = current
            .as_ref()
            .is_none_or(|known| Some(&known.fingerprint) == details.previous_fingerprint.as_ref());
        let already = current
            .as_ref()
            .is_some_and(|k| k.public_key == details.public_key);
        if !replaces_reviewed_key && !already {
            return Err(Error::new(
                ErrorCode::HostKeyChanged,
                "The trusted identity changed meanwhile. Connect again to review it.",
            ));
        }
        self.library()
            .trust_host(enodia_ssh::keys::known_host(&details)?)
            .await?;
        self.emit(ClientEvent::LibraryChanged);
        Ok(())
    }
}
