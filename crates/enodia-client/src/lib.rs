//! The whole Enodia client without a user interface.
//!
//! Composes vault, storage, SSH, PTY and sessions. The desktop app is a thin
//! layer over [`Client`]; tests and future front ends use it directly.

mod backup;
mod connector;
mod files;
mod identities;
mod import;
mod layout;
mod managed;
mod monitor;
mod peers;
mod preferences;
mod recent;
mod server;
mod sessions;
mod sync;
mod tmux;
mod vault;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, PoisonError, RwLock},
    time::{Duration, Instant},
};

use enodia_core::{Result, domain::Host, library::Library, ports::RecordRepository};
use enodia_ssh::{Target, WeakConnection};
use enodia_storage::Store;
use enodia_sync::{SyncEngine, SyncedLibrary};
use enodia_vault::{KeyStore, Vault, VaultHeader};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

pub use enodia_protocol::api::{ManagedSession, RelayTarget};
pub use files::{Direction, TransferInfo, TransferState};
pub use import::{ImportPreview, ImportReport, ImportSelection, PreviewHost};
pub use monitor::HostMetrics;
pub use peers::{PeerInfo, PeersStatus};
pub use preferences::{Preferences, Theme};
pub use sessions::{OpenRequest, SessionInfo, SessionSource};
pub use sync::{
    ConflictInfo, DeviceInfo, Field, PairingState, ServerStatus, SyncOverview, VersionInfo,
};
pub use tmux::TmuxSession;
pub use vault::{VaultState, VaultStatus};

/// Something the UI should refresh after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientEvent {
    VaultChanged,
    LibraryChanged,
    SessionsChanged,
    /// Sync status, devices or conflicts.
    SyncChanged,
    PairingChanged,
    /// Asks the background task for an exchange now.
    SyncRequested,
}

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    store: Store,
    vault: Vault,
    header: tokio::sync::Mutex<Option<VaultHeader>>,
    keystore: Arc<dyn KeyStore>,
    repo: Arc<dyn RecordRepository>,
    library: Library,
    sessions: RwLock<HashMap<Uuid, Arc<sessions::Entry>>>,
    /// Live connections by host, so SFTP and monitoring can share them.
    connections: Mutex<HashMap<Uuid, (Target, WeakConnection)>>,
    /// Hosts reached by address without saving them. Gone after a restart.
    unsaved: Mutex<Vec<Host>>,
    /// Guards the read and write of the last connection times.
    recent: tokio::sync::Mutex<()>,
    files: files::Files,
    sync: sync::SyncState,
    peers: peers::PeersState,
    monitors: Mutex<HashMap<Uuid, Arc<monitor::Monitor>>>,
    import: Mutex<Option<import::Pending>>,
    preferences: watch::Sender<Preferences>,
    activity: Mutex<Instant>,
    events: broadcast::Sender<ClientEvent>,
}

impl Client {
    /// Opens the profile in `directory`. Never touches the network.
    pub async fn open(directory: &Path, keystore: Arc<dyn KeyStore>) -> Result<Self> {
        let store = Store::open(directory).await?;
        let vault = Vault::default();
        let header = vault::load_header(&store).await?;
        let preferences = preferences::load(&store).await?;
        let repo: Arc<dyn RecordRepository> =
            Arc::new(SyncedLibrary::new(store.clone(), vault.clone()));
        let sync = sync::SyncState::new(SyncEngine::new(store.clone(), vault.clone()));
        let client = Self {
            inner: Arc::new(Inner {
                sync,
                peers: peers::PeersState::default(),
                monitors: Mutex::default(),
                store,
                vault,
                header: tokio::sync::Mutex::new(header),
                keystore,
                library: Library::new(repo.clone()),
                repo,
                sessions: RwLock::default(),
                connections: Mutex::default(),
                unsaved: Mutex::default(),
                recent: tokio::sync::Mutex::default(),
                files: files::Files::default(),
                import: Mutex::default(),
                preferences: watch::Sender::new(preferences),
                activity: Mutex::new(Instant::now()),
                events: broadcast::channel(64).0,
            }),
        };
        client.spawn_auto_lock();
        client.spawn_sync();
        client.spawn_peers();
        Ok(client)
    }

    /// Hosts, groups, identities, snippets and workspaces.
    pub fn library(&self) -> &Library {
        &self.inner.library
    }

    pub fn events(&self) -> broadcast::Receiver<ClientEvent> {
        self.inner.events.subscribe()
    }

    pub fn emit(&self, event: ClientEvent) {
        // Having no listener is fine.
        let _ = self.inner.events.send(event);
    }

    /// Records user activity, which postpones the automatic lock.
    pub fn touch(&self) {
        *self
            .inner
            .activity
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn spawn_auto_lock(&self) {
        let weak = Arc::downgrade(&self.inner);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let Some(inner) = weak.upgrade() else { return };
                let client = Self { inner };
                let minutes = client.preferences().vault_timeout_minutes;
                let idle = client
                    .inner
                    .activity
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .elapsed();
                if minutes > 0
                    && client.inner.vault.is_unlocked()
                    && idle >= Duration::from_secs(u64::from(minutes) * 60)
                {
                    client.lock_vault();
                }
            }
        });
    }
}
