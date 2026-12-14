//! Remote files over an existing SSH connection.
//!
//! Uses its own channel, so failures here never reach a terminal. Nothing the
//! server says is trusted: names are checked before they become paths.

mod path;
mod transfer;

use std::time::Duration;

use enodia_core::{Error, ErrorCode, Result};
use enodia_ssh::SshConnection;
use russh_sftp::{
    client::{Config, SftpSession, error::Error as SftpError, fs::Metadata},
    protocol::StatusCode,
};
use serde::Serialize;

pub use path::{child, local_name, parent};

const MAX_ENTRIES: usize = 10_000;
/// Recursive deletes stop here instead of running for hours.
const MAX_DELETE: usize = 50_000;
const MAX_DEPTH: usize = 64;
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const REQUEST_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    /// Seconds since the Unix epoch.
    pub modified: Option<u32>,
    /// Permission bits, such as `0o644`.
    pub mode: Option<u32>,
    /// Names that are not valid UTF-8 or could escape the directory are shown
    /// but cannot be used.
    pub usable: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    pub path: String,
    pub entries: Vec<Entry>,
    pub truncated: bool,
}

pub struct Sftp {
    session: SftpSession,
    connection: SshConnection,
}

impl Sftp {
    pub async fn open(connection: SshConnection) -> Result<Self> {
        let stream = connection.open_subsystem("sftp").await?;
        let config = Config {
            request_timeout_secs: REQUEST_TIMEOUT_SECS,
            ..Config::default()
        };
        let session = SftpSession::new_with_config(stream, config)
            .await
            .map_err(|_| {
                Error::new(
                    ErrorCode::Unsupported,
                    "The host does not offer file access (SFTP).",
                )
            })?;
        Ok(Self {
            session,
            connection,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.connection.is_closed()
    }

    /// Lists `path`, or the home directory. The returned path is absolute.
    pub async fn list(&self, path: Option<&str>) -> Result<Listing> {
        let work = async {
            let path = self
                .session
                .canonicalize(path.unwrap_or("."))
                .await
                .map_err(|e| self.failed(&e))?
                .to_string();
            let read = self
                .session
                .read_dir(path.as_str())
                .await
                .map_err(|e| self.failed(&e))?;
            let mut entries: Vec<Entry> = read
                .take(MAX_ENTRIES + 1)
                .map(|entry| {
                    let name = entry.file_name().to_string();
                    let metadata = entry.metadata();
                    Entry {
                        usable: path::is_component(&name) && !name.contains('\u{fffd}'),
                        kind: kind(&metadata),
                        size: metadata.size,
                        modified: metadata.mtime,
                        mode: metadata.permissions.map(|mode| mode & 0o7777),
                        name,
                    }
                })
                .collect();
            let truncated = entries.len() > MAX_ENTRIES;
            entries.truncate(MAX_ENTRIES);
            entries.sort_by_cached_key(|e| (e.kind != EntryKind::Directory, e.name.to_lowercase()));
            Ok(Listing {
                path,
                entries,
                truncated,
            })
        };
        tokio::time::timeout(LIST_TIMEOUT, work)
            .await
            .map_err(|_| Error::new(ErrorCode::Timeout, "The host did not answer in time."))?
    }

    pub async fn create_directory(&self, directory: &str, name: &str) -> Result<()> {
        let path = child(directory, name)?;
        self.refuse_existing(&path).await?;
        self.session
            .create_dir(path)
            .await
            .map_err(|e| self.failed(&e))
    }

    /// Renames inside one directory. Never replaces an existing entry.
    pub async fn rename(&self, directory: &str, from: &str, to: &str) -> Result<()> {
        let source = child(directory, from)?;
        let target = child(directory, to)?;
        self.refuse_existing(&target).await?;
        self.session
            .rename(source, target)
            .await
            .map_err(|e| self.failed(&e))
    }

    /// Deletes an entry and, for directories, everything inside. Links are
    /// removed, never followed.
    pub async fn delete(&self, directory: &str, name: &str) -> Result<()> {
        let root = child(directory, name)?;
        // Directories are visited twice: to list them, then to remove them.
        let mut stack = vec![(root, 0_usize, false)];
        let mut seen = 0;
        while let Some((path, depth, emptied)) = stack.pop() {
            if emptied {
                self.session
                    .remove_dir(path)
                    .await
                    .map_err(|e| self.failed(&e))?;
                continue;
            }
            seen += 1;
            if seen > MAX_DELETE || depth > MAX_DEPTH {
                return Err(Error::new(
                    ErrorCode::LimitExceeded,
                    "This folder is too large to delete here. Some items were removed.",
                ));
            }
            let metadata = self
                .session
                .symlink_metadata(path.as_str())
                .await
                .map_err(|e| self.failed(&e))?;
            if kind(&metadata) != EntryKind::Directory {
                self.session
                    .remove_file(path)
                    .await
                    .map_err(|e| self.failed(&e))?;
                continue;
            }
            let entries = self
                .session
                .read_dir(path.as_str())
                .await
                .map_err(|e| self.failed(&e))?;
            stack.push((path.clone(), depth, true));
            for entry in entries {
                stack.push((
                    child(&path, &entry.file_name().to_string())?,
                    depth + 1,
                    false,
                ));
            }
        }
        Ok(())
    }

    async fn lookup(&self, path: &str) -> Result<Option<Metadata>> {
        match self.session.symlink_metadata(path).await {
            Ok(metadata) => Ok(Some(metadata)),
            Err(SftpError::Status(status)) if status.status_code == StatusCode::NoSuchFile => {
                Ok(None)
            }
            Err(error) => Err(self.failed(&error)),
        }
    }

    async fn refuse_existing(&self, path: &str) -> Result<()> {
        match self.lookup(path).await? {
            Some(_) => Err(exists()),
            None => Ok(()),
        }
    }

    fn failed(&self, error: &SftpError) -> Error {
        if self.is_closed() {
            return disconnected();
        }
        match error {
            // The server's own text is not shown: it is untrusted.
            SftpError::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => Error::new(
                    ErrorCode::NotFound,
                    "The file or folder no longer exists on the host.",
                ),
                StatusCode::PermissionDenied => {
                    Error::new(ErrorCode::PermissionDenied, "The host denied permission.")
                }
                StatusCode::OpUnsupported => Error::new(
                    ErrorCode::Unsupported,
                    "The host does not support this operation.",
                ),
                StatusCode::NoConnection | StatusCode::ConnectionLost => disconnected(),
                _ => Error::internal("The host could not complete the operation."),
            },
            SftpError::Timeout => {
                Error::new(ErrorCode::Timeout, "The host did not answer in time.")
            }
            _ => disconnected(),
        }
    }
}

fn exists() -> Error {
    Error::new(
        ErrorCode::AlreadyExists,
        "An item with this name already exists.",
    )
}

fn disconnected() -> Error {
    Error::new(
        ErrorCode::Disconnected,
        "File access was interrupted. Connect again to continue.",
    )
}

fn kind(metadata: &Metadata) -> EntryKind {
    let kind = metadata.file_type();
    if metadata.permissions.is_none() {
        EntryKind::Other
    } else if kind.is_dir() {
        EntryKind::Directory
    } else if kind.is_file() {
        EntryKind::File
    } else if kind.is_symlink() {
        EntryKind::Symlink
    } else {
        EntryKind::Other
    }
}
