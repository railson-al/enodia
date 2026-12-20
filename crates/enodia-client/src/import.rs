//! OpenSSH import: preview first, then only what the user selected.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::PoisonError,
};

use enodia_core::{
    Error, ErrorCode, Result,
    domain::{Credential, HostDraft, Identity},
};
use enodia_ssh::config::{Import, ImportedHost, Warning};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Client, ClientEvent};

const MAX_KEY: u64 = 64 * 1024;

pub(crate) struct Pending {
    file: PathBuf,
    home: PathBuf,
    import: Import,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportPreview {
    pub hosts: Vec<PreviewHost>,
    pub warnings: Vec<Warning>,
    pub includes: Vec<String>,
    pub has_known_hosts: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewHost {
    #[serde(flatten)]
    pub host: ImportedHost,
    /// The library already has this address, port and user.
    pub duplicate: bool,
    /// Why the host cannot be imported as it is.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ImportSelection {
    pub aliases: Vec<String>,
    /// For hosts whose file does not name a user.
    pub default_username: String,
    pub keys: bool,
    pub known_hosts: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub hosts: usize,
    pub keys: usize,
    pub known_hosts: usize,
    /// Key files that could not be imported, with the reason.
    pub skipped_keys: Vec<String>,
}

fn known_hosts(home: &Path) -> PathBuf {
    home.join(".ssh").join("known_hosts")
}

fn draft(host: &ImportedHost, username: &str) -> HostDraft {
    HostDraft {
        id: None,
        name: host.alias.clone(),
        address: host.address.clone(),
        port: host.port,
        username: if host.username.is_empty() {
            username.to_owned()
        } else {
            host.username.clone()
        },
        identity_id: None,
        group_id: None,
        tags: Vec::new(),
        notes: String::new(),
        session_mode: Default::default(),
        environment: Default::default(),
        icon: None,
        color: None,
    }
}

impl Client {
    /// Parses `file` and remembers the result for [`Self::import_openssh`].
    pub async fn preview_openssh(
        &self,
        file: PathBuf,
        home: PathBuf,
        follow_includes: bool,
    ) -> Result<ImportPreview> {
        let (path, base) = (file.clone(), home.clone());
        let import = tokio::task::spawn_blocking(move || {
            enodia_ssh::config::parse(&path, &base, follow_includes)
        })
        .await
        .map_err(|_| Error::internal("The file could not be read."))??;
        let existing = self.library().hosts().await?;
        let hosts = import
            .hosts
            .iter()
            .map(|host| PreviewHost {
                duplicate: existing.iter().any(|h| {
                    h.address == host.address
                        && h.port == host.port
                        && (host.username.is_empty() || h.username == host.username)
                }),
                problem: draft(host, "user").validate(0).err().map(|e| e.message),
                host: host.clone(),
            })
            .collect();
        let preview = ImportPreview {
            hosts,
            warnings: import.warnings.clone(),
            includes: import.includes.clone(),
            has_known_hosts: known_hosts(&home).is_file(),
        };
        *self
            .inner
            .import
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(Pending { file, home, import });
        Ok(preview)
    }

    /// Reads the previewed file again with its `Include` files.
    pub async fn preview_openssh_includes(&self) -> Result<ImportPreview> {
        let (file, home) = self
            .inner
            .import
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|pending| (pending.file.clone(), pending.home.clone()))
            .ok_or_else(nothing_pending)?;
        self.preview_openssh(file, home, true).await
    }

    pub async fn import_openssh(&self, selection: ImportSelection) -> Result<ImportReport> {
        let (selected, home) = {
            let pending = self
                .inner
                .import
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let pending = pending.as_ref().ok_or_else(nothing_pending)?;
            let selected: Vec<ImportedHost> = pending
                .import
                .hosts
                .iter()
                .filter(|host| selection.aliases.contains(&host.alias))
                .cloned()
                .collect();
            (selected, pending.home.clone())
        };
        let mut drafts = selected
            .iter()
            .map(|host| draft(host, &selection.default_username))
            .collect::<Vec<_>>();
        // Nothing is stored when one host is invalid.
        for draft in &drafts {
            draft.clone().validate(0).map_err(|e| {
                Error::invalid(format!("{}: {}", draft.name.escape_debug(), e.message))
            })?;
        }
        let mut report = ImportReport::default();
        if selection.keys {
            let identities = self.import_key_files(&selected, &mut report).await?;
            for (draft, host) in drafts.iter_mut().zip(&selected) {
                draft.identity_id = host
                    .identity_file
                    .as_ref()
                    .and_then(|file| identities.get(file))
                    .copied();
            }
        }
        if selection.known_hosts {
            for host in &selected {
                let trusted = self.library().known_host(&host.address, host.port).await?;
                let (file, address, port) = (known_hosts(&home), host.address.clone(), host.port);
                let found = tokio::task::spawn_blocking(move || {
                    enodia_ssh::config::known_host(&file, &address, port)
                })
                .await
                .ok()
                .flatten();
                // Trust the user already gave in Enodia is never replaced.
                if let (None, Some(known)) = (trusted, found) {
                    self.library().trust_host(known).await?;
                    report.known_hosts += 1;
                }
            }
        }
        report.hosts = self.library().import_hosts(drafts).await?.len();
        *self
            .inner
            .import
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        self.emit(ClientEvent::LibraryChanged);
        Ok(report)
    }

    /// Imports each key file once, reusing identities with the same key.
    async fn import_key_files(
        &self,
        hosts: &[ImportedHost],
        report: &mut ImportReport,
    ) -> Result<HashMap<PathBuf, Uuid>> {
        let mut known: HashMap<String, Uuid> = self
            .library()
            .identities()
            .await?
            .into_iter()
            .filter_map(|identity| Some((identity.fingerprint?, identity.id)))
            .collect();
        let mut files: Vec<&PathBuf> = hosts
            .iter()
            .filter_map(|h| h.identity_file.as_ref())
            .collect();
        files.sort();
        files.dedup();
        let mut out = HashMap::new();
        for file in files {
            let name = file
                .file_name()
                .map_or_else(|| "key".to_owned(), |n| n.to_string_lossy().into_owned());
            let path = file.clone();
            let credential = tokio::task::spawn_blocking(move || {
                let text = read_key(&path)?;
                enodia_ssh::keys::import(&text, None)
            })
            .await
            .map_err(|_| Error::internal("The key could not be imported."))?;
            let fingerprint = match &credential {
                Ok(Credential::Key { fingerprint, .. }) => fingerprint.clone(),
                Ok(Credential::Password { .. }) => continue,
                Err(error) => {
                    report
                        .skipped_keys
                        .push(format!("{name}: {}", error.message));
                    continue;
                }
            };
            if let Some(id) = known.get(&fingerprint) {
                out.insert(file.clone(), *id);
                continue;
            }
            let identity = Identity {
                id: Uuid::new_v4(),
                name,
                credential: credential?,
            };
            let id = self.library().save_identity(identity).await?.id;
            known.insert(fingerprint, id);
            out.insert(file.clone(), id);
            report.keys += 1;
        }
        Ok(out)
    }
}

fn nothing_pending() -> Error {
    Error::invalid("Choose an SSH configuration file first.")
}

fn read_key(path: &Path) -> Result<Zeroizing<String>> {
    use std::io::Read;
    let denied = || Error::new(ErrorCode::PermissionDenied, "The file could not be read.");
    if !std::fs::metadata(path).map_err(|_| denied())?.is_file() {
        return Err(denied());
    }
    let mut text = Zeroizing::new(String::new());
    std::fs::File::open(path)
        .map_err(|_| denied())?
        .take(MAX_KEY)
        .read_to_string(&mut text)
        .map_err(|_| denied())?;
    Ok(text)
}
