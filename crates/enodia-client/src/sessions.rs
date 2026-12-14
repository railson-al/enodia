use std::sync::{Arc, Mutex, PoisonError};

use enodia_core::{
    Error, Result,
    domain::{Credential, HostDraft, Identity, SessionMode},
};
use enodia_session::{Connector, Session, SessionConfig, SessionState, Size};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Client, ClientEvent,
    connector::{HostConnector, LocalConnector},
    tmux::{self, TmuxTarget},
};

const MAX_SESSIONS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionSource {
    Local,
    Host {
        host_id: Uuid,
        /// tmux session to attach to. Chosen by Enodia, never by the user.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tmux: Option<String>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct OpenRequest {
    pub source: SessionSource,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionInfo {
    pub id: Uuid,
    pub title: String,
    pub source: SessionSource,
    pub state: SessionState,
}

pub(crate) struct Entry {
    session: Session,
    title: String,
    source: SessionSource,
    host: Option<Arc<HostConnector>>,
}

impl Entry {
    fn info(&self) -> SessionInfo {
        SessionInfo {
            id: self.session.id,
            title: self.title.clone(),
            source: self.source.clone(),
            state: self.session.state(),
        }
    }
}

/// Borrowed access to a running session.
pub struct SessionRef(Arc<Entry>);

impl std::ops::Deref for SessionRef {
    type Target = Session;

    fn deref(&self) -> &Session {
        &self.0.session
    }
}

impl Client {
    pub async fn open_session(&self, request: OpenRequest) -> Result<SessionInfo> {
        let size = Size {
            cols: request.cols.max(1),
            rows: request.rows.max(1),
        };
        let mut source = request.source;
        let (title, connector, host): (_, Arc<dyn Connector>, _) = match &mut source {
            SessionSource::Local => {
                let shell = self.preferences().shell;
                ("Local".to_owned(), Arc::new(LocalConnector { shell }), None)
            }
            SessionSource::Host { host_id, tmux } => {
                let host = self.library().host(*host_id).await?;
                let existing = tmux.is_some();
                if let Some(name) = tmux {
                    tmux::validate(name)?;
                } else if host.session_mode == SessionMode::Tmux {
                    *tmux = Some(tmux::new_name());
                }
                let connector = Arc::new(HostConnector {
                    client: Arc::downgrade(&self.inner),
                    host_id: *host_id,
                    tmux: tmux.clone().map(|name| TmuxTarget::new(name, existing)),
                    password: Mutex::default(),
                });
                (host.name, connector.clone(), Some(connector))
            }
        };
        let config = SessionConfig {
            reconnect: self.reconnect_policy(),
            ..SessionConfig::new(size)
        };
        let mut sessions = self
            .inner
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if sessions.len() >= MAX_SESSIONS {
            return Err(Error::new(
                enodia_core::ErrorCode::LimitExceeded,
                "Too many open sessions. Close some first.",
            ));
        }
        let session = Session::spawn(connector, config);
        let entry = Arc::new(Entry {
            session,
            title,
            source,
            host,
        });
        let info = entry.info();
        sessions.insert(info.id, entry);
        drop(sessions);
        self.emit(ClientEvent::SessionsChanged);
        Ok(info)
    }

    pub fn sessions(&self) -> Vec<SessionInfo> {
        let sessions = self
            .inner
            .sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        sessions.values().map(|entry| entry.info()).collect()
    }

    pub fn session(&self, id: Uuid) -> Result<SessionRef> {
        let sessions = self
            .inner
            .sessions
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        sessions
            .get(&id)
            .cloned()
            .map(SessionRef)
            .ok_or_else(|| Error::not_found("Session"))
    }

    /// Retries a session with a typed password, optionally saving it to the
    /// vault as a new identity for the host.
    pub async fn authenticate_session(
        &self,
        id: Uuid,
        password: Zeroizing<String>,
        save: bool,
    ) -> Result<()> {
        let session = self.session(id)?;
        let connector = session
            .0
            .host
            .as_ref()
            .ok_or_else(|| Error::invalid("This session does not use a password."))?;
        if save {
            let host = self.library().host(connector.host_id).await?;
            let identity = Identity {
                id: Uuid::new_v4(),
                name: format!("{}@{}", host.username, host.name),
                credential: Credential::Password {
                    password: password.to_string(),
                },
            };
            let identity_id = Some(identity.id);
            self.library().save_identity(identity).await?;
            self.library()
                .save_host(HostDraft {
                    id: Some(host.id),
                    name: host.name,
                    address: host.address,
                    port: host.port,
                    username: host.username,
                    identity_id,
                    group_id: host.group_id,
                    tags: host.tags,
                    notes: host.notes,
                    session_mode: host.session_mode,
                })
                .await?;
            self.emit(ClientEvent::LibraryChanged);
        }
        *connector
            .password
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(password);
        session.reconnect().await
    }

    pub fn close_session(&self, id: Uuid) {
        let mut sessions = self
            .inner
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = sessions.remove(&id) {
            entry.session.close();
            drop(sessions);
            self.emit(ClientEvent::SessionsChanged);
        }
    }

    pub fn close_all_sessions(&self) {
        let mut sessions = self
            .inner
            .sessions
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        for (_, entry) in sessions.drain() {
            entry.session.close();
        }
        drop(sessions);
        self.emit(ClientEvent::SessionsChanged);
    }
}
