use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use bytes::Bytes;
use enodia_core::{
    Error, ErrorCode, Result,
    ports::{TerminalTransport, TransportEvent, TransportInput},
};
use rand::RngExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::ring::{Ring, Subscription};

const DEFAULT_BUFFER: usize = 2 * 1024 * 1024;
const INPUT_QUEUE: usize = 64;
/// Largest single write; bigger pastes are split by the caller.
const MAX_WRITE: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SessionState {
    Created,
    Connecting,
    VerifyingHost,
    Authenticating,
    Connected,
    Reconnecting {
        attempt: u32,
        error: Option<Error>,
    },
    /// `error: None` is an orderly exit of the shell.
    Disconnected {
        exit_code: Option<u32>,
        error: Option<Error>,
    },
    Closed,
}

/// Lets a connector report handshake progress.
#[derive(Clone)]
pub struct Progress(watch::Sender<SessionState>);

impl Progress {
    pub fn report(&self, state: SessionState) {
        self.0.send_replace(state);
    }
}

/// Opens the transport of a session. Called again for every reconnection.
#[async_trait]
pub trait Connector: Send + Sync + 'static {
    async fn connect(
        &self,
        size: Size,
        progress: Progress,
        cancel: CancellationToken,
    ) -> Result<TerminalTransport>;
}

#[derive(Debug, Clone, Copy)]
pub struct ReconnectPolicy {
    /// Zero disables automatic reconnection.
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 5,
            base_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
        }
    }
}

impl ReconnectPolicy {
    /// Exponential backoff with jitter in the upper half of the range.
    fn delay(&self, attempt: u32) -> Duration {
        let ceiling = self
            .base_delay
            .saturating_mul(2_u32.saturating_pow(attempt.saturating_sub(1)))
            .min(self.max_delay);
        ceiling.mul_f64(rand::rng().random_range(0.5..=1.0))
    }
}

pub struct SessionConfig {
    pub size: Size,
    pub reconnect: ReconnectPolicy,
    pub buffer: usize,
}

impl SessionConfig {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            reconnect: ReconnectPolicy::default(),
            buffer: DEFAULT_BUFFER,
        }
    }
}

enum Command {
    Write(Bytes),
    Reconnect,
}

/// Handle to a supervised session. Dropping the last one ends the session.
pub struct Session {
    pub id: Uuid,
    commands: mpsc::Sender<Command>,
    size: watch::Sender<Size>,
    state: watch::Receiver<SessionState>,
    ring: Arc<Ring>,
    cancel: CancellationToken,
}

impl Session {
    pub fn spawn(connector: Arc<dyn Connector>, config: SessionConfig) -> Self {
        let (commands, receiver) = mpsc::channel(INPUT_QUEUE);
        let (size, size_changes) = watch::channel(config.size);
        let (progress, state) = watch::channel(SessionState::Created);
        let ring = Ring::new(config.buffer);
        let cancel = CancellationToken::new();
        let supervisor = Supervisor {
            connector,
            policy: config.reconnect,
            commands: receiver,
            size: size_changes,
            state: progress,
            ring: ring.clone(),
        };
        let token = cancel.clone();
        tokio::spawn(async move { supervisor.run(token).await });
        Self {
            id: Uuid::new_v4(),
            commands,
            size,
            state,
            ring,
            cancel,
        }
    }

    /// Queues input. Waits while the transport is congested.
    pub async fn write(&self, data: Bytes) -> Result<()> {
        if data.len() > MAX_WRITE {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This input is too large.",
            ));
        }
        if !matches!(*self.state.borrow(), SessionState::Connected) {
            return Err(Error::new(
                ErrorCode::Disconnected,
                "The session is not connected.",
            ));
        }
        self.command(Command::Write(data)).await
    }

    pub fn resize(&self, size: Size) -> Result<()> {
        if size.cols == 0 || size.rows == 0 {
            return Err(Error::invalid("Invalid terminal size."));
        }
        self.size.send_if_modified(|current| {
            let changed = *current != size;
            *current = size;
            changed
        });
        Ok(())
    }

    /// Starts a new connection after a disconnect. Never replays input.
    pub async fn reconnect(&self) -> Result<()> {
        self.command(Command::Reconnect).await
    }

    pub fn close(&self) {
        self.cancel.cancel();
    }

    pub fn state(&self) -> SessionState {
        self.state.borrow().clone()
    }

    pub fn watch(&self) -> watch::Receiver<SessionState> {
        self.state.clone()
    }

    /// A paced view slows the session down until it calls [`Self::ack`].
    pub fn subscribe(&self, from: Option<u64>, paced: bool) -> Subscription {
        self.ring.subscribe(from, paced)
    }

    pub fn ack(&self, view: u64, cursor: u64) {
        self.ring.ack(view, cursor);
    }

    async fn command(&self, command: Command) -> Result<()> {
        self.commands
            .send(command)
            .await
            .map_err(|_| Error::new(ErrorCode::Disconnected, "The session has ended."))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct Supervisor {
    connector: Arc<dyn Connector>,
    policy: ReconnectPolicy,
    commands: mpsc::Receiver<Command>,
    size: watch::Receiver<Size>,
    state: watch::Sender<SessionState>,
    ring: Arc<Ring>,
}

impl Supervisor {
    async fn run(mut self, cancel: CancellationToken) {
        tokio::select! {
            () = cancel.cancelled() => {}
            () = self.lifecycle(cancel.clone()) => {}
        }
        self.state.send_replace(SessionState::Closed);
        self.ring.close();
    }

    async fn lifecycle(&mut self, cancel: CancellationToken) {
        // Counts failures since the last time the session was connected.
        // Only a session that did connect retries on its own.
        let mut attempt = 0;
        loop {
            let size = *self.size.borrow_and_update();
            let progress = Progress(self.state.clone());
            let (exit_code, error) = match self
                .connector
                .connect(size, progress, cancel.child_token())
                .await
            {
                Ok(transport) => {
                    // Keystrokes typed for the previous connection must not
                    // reach the new one.
                    while self.commands.try_recv().is_ok() {}
                    self.state.send_replace(SessionState::Connected);
                    attempt = 0;
                    let outcome = self.relay(transport).await;
                    if outcome.1.is_some() {
                        attempt = 1;
                    }
                    outcome
                }
                Err(error) => {
                    if attempt > 0 {
                        attempt += 1;
                    }
                    (None, Some(error))
                }
            };
            let retry = error.as_ref().is_some_and(|e| e.retryable)
                && (1..=self.policy.max_attempts).contains(&attempt);
            if retry {
                self.state
                    .send_replace(SessionState::Reconnecting { attempt, error });
                tokio::select! {
                    () = tokio::time::sleep(self.policy.delay(attempt)) => {}
                    () = reconnect_requested(&mut self.commands) => {}
                }
            } else {
                self.state
                    .send_replace(SessionState::Disconnected { exit_code, error });
                attempt = 0;
                reconnect_requested(&mut self.commands).await;
            }
        }
    }

    /// Runs one connection until it ends.
    async fn relay(&mut self, transport: TerminalTransport) -> (Option<u32>, Option<Error>) {
        let TerminalTransport { input, mut output } = transport;
        let ring = self.ring.clone();
        let incoming = async {
            loop {
                ring.writable().await;
                match output.recv().await {
                    Some(TransportEvent::Data(data)) => ring.push(&data),
                    Some(TransportEvent::Closed { exit_code, error }) => return (exit_code, error),
                    None => {
                        let error = Error::new(ErrorCode::Disconnected, "The connection was lost.");
                        return (None, Some(error));
                    }
                }
            }
        };
        let outgoing = async {
            loop {
                let next = tokio::select! {
                    command = self.commands.recv() => match command {
                        Some(Command::Write(data)) => TransportInput::Data(data),
                        Some(Command::Reconnect) => continue,
                        None => break,
                    },
                    Ok(()) = self.size.changed() => {
                        let Size { cols, rows } = *self.size.borrow_and_update();
                        TransportInput::Resize { cols, rows }
                    }
                };
                if input.send(next).await.is_err() {
                    break;
                }
            }
            // The transport reports why it ended through `incoming`.
            std::future::pending::<()>().await;
        };
        tokio::select! {
            outcome = incoming => outcome,
            () = outgoing => (None, None),
        }
    }
}

/// Waits for an explicit reconnect, discarding any other input.
async fn reconnect_requested(commands: &mut mpsc::Receiver<Command>) {
    loop {
        match commands.recv().await {
            Some(Command::Reconnect) => return,
            Some(Command::Write(_)) => {}
            None => std::future::pending::<()>().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::sync::Mutex;

    type Far = (mpsc::Receiver<TransportInput>, mpsc::Sender<TransportEvent>);

    struct Fake {
        attempts: AtomicU32,
        fail: AtomicU32,
        accepted: mpsc::Sender<Far>,
    }

    #[async_trait]
    impl Connector for Fake {
        async fn connect(
            &self,
            _: Size,
            _: Progress,
            _: CancellationToken,
        ) -> Result<TerminalTransport> {
            self.attempts.fetch_add(1, Ordering::SeqCst);
            if self.fail.load(Ordering::SeqCst) > 0 {
                self.fail.fetch_sub(1, Ordering::SeqCst);
                return Err(Error::new(ErrorCode::Unreachable, "down"));
            }
            let (input, far_in) = mpsc::channel(8);
            let (far_out, output) = mpsc::channel(8);
            self.accepted.send((far_in, far_out)).await.unwrap();
            Ok(TerminalTransport { input, output })
        }
    }

    fn start(fail: u32, max_attempts: u32) -> (Session, Arc<Fake>, Mutex<mpsc::Receiver<Far>>) {
        let (accepted, far) = mpsc::channel(8);
        let fake = Arc::new(Fake {
            attempts: 0.into(),
            fail: fail.into(),
            accepted,
        });
        let config = SessionConfig {
            reconnect: ReconnectPolicy {
                max_attempts,
                base_delay: Duration::from_millis(5),
                max_delay: Duration::from_millis(10),
            },
            ..SessionConfig::new(Size { cols: 80, rows: 24 })
        };
        (Session::spawn(fake.clone(), config), fake, Mutex::new(far))
    }

    async fn until(session: &Session, check: impl Fn(&SessionState) -> bool) {
        let mut state = session.watch();
        tokio::time::timeout(Duration::from_secs(5), state.wait_for(|s| check(s)))
            .await
            .expect("state not reached")
            .unwrap();
    }

    fn connected(s: &SessionState) -> bool {
        matches!(s, SessionState::Connected)
    }

    #[tokio::test]
    async fn a_first_failure_does_not_retry_on_its_own() {
        let (session, fake, far) = start(1, 5);
        until(&session, |s| {
            matches!(s, SessionState::Disconnected { error: Some(_), .. })
        })
        .await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(fake.attempts.load(Ordering::SeqCst), 1);
        session.reconnect().await.unwrap();
        until(&session, connected).await;
        drop(far);
    }

    #[tokio::test]
    async fn reconnects_after_a_drop_without_replaying_input() {
        let (session, fake, far) = start(0, 5);
        let (mut input, output) = far.lock().await.recv().await.unwrap();
        until(&session, connected).await;
        session.write("first".into()).await.unwrap();
        assert!(matches!(input.recv().await, Some(TransportInput::Data(d)) if d == "first"));
        fake.fail.store(2, Ordering::SeqCst);
        drop((input, output));
        let (mut input, output) = far.lock().await.recv().await.unwrap();
        until(&session, connected).await;
        session.write("second".into()).await.unwrap();
        assert!(matches!(input.recv().await, Some(TransportInput::Data(d)) if d == "second"));
        assert_eq!(fake.attempts.load(Ordering::SeqCst), 4);
        drop(output);
    }

    #[tokio::test]
    async fn gives_up_after_the_limit_and_orderly_exit_never_retries() {
        let (session, fake, far) = start(0, 2);
        let pair = far.lock().await.recv().await.unwrap();
        fake.fail.store(99, Ordering::SeqCst);
        drop(pair);
        until(&session, |s| {
            matches!(s, SessionState::Disconnected { error: Some(_), .. })
        })
        .await;
        assert_eq!(fake.attempts.load(Ordering::SeqCst), 3);
        fake.fail.store(0, Ordering::SeqCst);
        session.reconnect().await.unwrap();
        let (_input, output) = far.lock().await.recv().await.unwrap();
        output
            .send(TransportEvent::Closed {
                exit_code: Some(0),
                error: None,
            })
            .await
            .unwrap();
        until(&session, |s| {
            matches!(
                s,
                SessionState::Disconnected {
                    exit_code: Some(0),
                    error: None
                }
            )
        })
        .await;
        assert!(session.write("x".into()).await.is_err());
    }

    #[tokio::test]
    async fn close_ends_the_transport_and_the_stream() {
        let (session, _fake, far) = start(0, 5);
        let (mut input, output) = far.lock().await.recv().await.unwrap();
        output
            .send(TransportEvent::Data("bye".into()))
            .await
            .unwrap();
        let mut view = session.subscribe(None, false);
        assert_eq!(view.next().await.unwrap().data, b"bye");
        session.close();
        assert_eq!(view.next().await, None);
        while input.recv().await.is_some() {}
        assert!(matches!(session.state(), SessionState::Closed));
    }
}
