use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use enodia_core::{Error, ErrorCode, Result};
use enodia_sftp::{Listing, Sftp};
use serde::Serialize;
use tokio::sync::{Semaphore, broadcast};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::Client;

const PARALLEL: usize = 3;
const MAX_JOBS: usize = 1_000;
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Download,
    Upload,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TransferState {
    Queued,
    Running,
    Completed,
    Cancelled,
    Failed { error: Error },
}

/// What the UI sees. Local paths stay in Rust.
#[derive(Debug, Clone, Serialize)]
pub struct TransferInfo {
    pub id: Uuid,
    pub host_id: Uuid,
    pub direction: Direction,
    pub name: String,
    pub remote: String,
    pub done: u64,
    pub total: Option<u64>,
    pub state: TransferState,
}

struct Job {
    local: PathBuf,
    info: Mutex<TransferInfo>,
    cancel: Mutex<CancellationToken>,
}

pub(crate) struct Files {
    open: Mutex<HashMap<Uuid, Arc<Sftp>>>,
    jobs: Mutex<HashMap<Uuid, Arc<Job>>>,
    slots: Arc<Semaphore>,
    events: broadcast::Sender<TransferInfo>,
}

impl Default for Files {
    fn default() -> Self {
        Self {
            open: Mutex::default(),
            jobs: Mutex::default(),
            slots: Arc::new(Semaphore::new(PARALLEL)),
            events: broadcast::channel(256).0,
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Client {
    /// Opens file access on a new channel, sharing a terminal's connection
    /// when there is one.
    pub async fn open_files(
        &self,
        host_id: Uuid,
        password: Option<Zeroizing<String>>,
    ) -> Result<()> {
        let connection = self.connection(host_id, password).await?;
        let sftp = Arc::new(Sftp::open(connection).await?);
        lock(&self.inner.files.open).insert(host_id, sftp);
        Ok(())
    }

    /// Transfers already running keep their channel until they finish.
    pub fn close_files(&self, host_id: Uuid) {
        lock(&self.inner.files.open).remove(&host_id);
    }

    pub(crate) fn close_all_files(&self) {
        for job in lock(&self.inner.files.jobs).values() {
            lock(&job.cancel).cancel();
        }
        lock(&self.inner.files.open).clear();
    }

    pub fn files(&self, host_id: Uuid) -> Result<Arc<Sftp>> {
        lock(&self.inner.files.open)
            .get(&host_id)
            .filter(|sftp| !sftp.is_closed())
            .cloned()
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::Disconnected,
                    "File access was interrupted. Connect again to continue.",
                )
            })
    }

    pub async fn list_files(&self, host_id: Uuid, path: Option<&str>) -> Result<Listing> {
        self.files(host_id)?.list(path).await
    }

    pub fn transfer_events(&self) -> broadcast::Receiver<TransferInfo> {
        self.inner.files.events.subscribe()
    }

    pub fn transfers(&self) -> Vec<TransferInfo> {
        lock(&self.inner.files.jobs)
            .values()
            .map(|job| lock(&job.info).clone())
            .collect()
    }

    /// Queues transfers as `(local path, remote path)`. Existing files are
    /// never replaced: those jobs fail and can be retried with consent.
    pub fn start_transfers(
        &self,
        host_id: Uuid,
        direction: Direction,
        paths: Vec<(PathBuf, String)>,
    ) -> Result<()> {
        self.files(host_id)?;
        if lock(&self.inner.files.jobs).len() + paths.len() > MAX_JOBS {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many transfers. Clear finished ones first.",
            ));
        }
        for (local, remote) in paths {
            let name = enodia_sftp::parent(&remote).map_or(remote.as_str(), |(_, name)| name);
            let info = TransferInfo {
                id: Uuid::new_v4(),
                host_id,
                direction,
                name: name.to_owned(),
                remote: remote.clone(),
                done: 0,
                total: None,
                state: TransferState::Queued,
            };
            let id = info.id;
            let job = Arc::new(Job {
                local,
                info: Mutex::new(info),
                cancel: Mutex::default(),
            });
            lock(&self.inner.files.jobs).insert(id, job.clone());
            self.run_job(job, false);
        }
        Ok(())
    }

    /// Runs a failed or cancelled transfer again from the start. `overwrite`
    /// is the user's answer about replacing the existing file.
    pub fn retry_transfer(&self, id: Uuid, overwrite: bool) -> Result<()> {
        let job = self.job(id)?;
        {
            let mut info = lock(&job.info);
            if !matches!(
                info.state,
                TransferState::Failed { .. } | TransferState::Cancelled
            ) {
                return Err(Error::invalid("This transfer is not finished."));
            }
            info.state = TransferState::Queued;
            info.done = 0;
            *lock(&job.cancel) = CancellationToken::new();
        }
        self.run_job(job, overwrite);
        Ok(())
    }

    pub fn cancel_transfer(&self, id: Uuid) -> Result<()> {
        lock(&self.job(id)?.cancel).cancel();
        Ok(())
    }

    pub fn clear_transfers(&self) {
        lock(&self.inner.files.jobs).retain(|_, job| {
            matches!(
                lock(&job.info).state,
                TransferState::Queued | TransferState::Running
            )
        });
    }

    fn job(&self, id: Uuid) -> Result<Arc<Job>> {
        lock(&self.inner.files.jobs)
            .get(&id)
            .cloned()
            .ok_or_else(|| Error::not_found("Transfer"))
    }

    fn run_job(&self, job: Arc<Job>, overwrite: bool) {
        let files = &self.inner.files;
        let (slots, events) = (files.slots.clone(), files.events.clone());
        let cancel = lock(&job.cancel).clone();
        let (host_id, direction, remote) = {
            let info = lock(&job.info);
            let _ = events.send(info.clone());
            (info.host_id, info.direction, info.remote.clone())
        };
        let client = self.clone();
        tokio::spawn(async move {
            let emit = |change: &dyn Fn(&mut TransferInfo)| {
                let mut info = lock(&job.info);
                change(&mut info);
                let _ = events.send(info.clone());
            };
            let work = async {
                let _slot = tokio::select! {
                    () = cancel.cancelled() => return Err(Error::cancelled()),
                    slot = slots.acquire() => slot.map_err(|_| Error::cancelled())?,
                };
                // Looked up late, so retries use a new connection.
                let sftp = client.files(host_id)?;
                drop(client);
                emit(&|info| info.state = TransferState::Running);
                let last = Mutex::new(Instant::now());
                let progress = |done: u64, total: Option<u64>| {
                    let mut last = lock(&last);
                    let due = last.elapsed() >= PROGRESS_INTERVAL;
                    let mut info = lock(&job.info);
                    (info.done, info.total) = (done, total);
                    if due {
                        *last = Instant::now();
                        let _ = events.send(info.clone());
                    }
                };
                match direction {
                    Direction::Download => {
                        sftp.download(&remote, &job.local, overwrite, &progress, &cancel)
                            .await
                    }
                    Direction::Upload => {
                        sftp.upload(&job.local, &remote, overwrite, &progress, &cancel)
                            .await
                    }
                }
            };
            let state = match work.await {
                Ok(()) => TransferState::Completed,
                Err(error) if error.code == ErrorCode::Cancelled => TransferState::Cancelled,
                Err(error) => TransferState::Failed { error },
            };
            emit(&|info| info.state = state.clone());
        });
    }
}
