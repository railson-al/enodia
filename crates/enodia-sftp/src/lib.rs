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
    client::{Config, RawSftpSession, SftpSession, error::Error as SftpError, fs::Metadata},
    protocol::{File, StatusCode},
};
use serde::Serialize;

pub use path::{child, local_name, parent};

const MAX_ENTRIES: usize = 10_000;
/// Recursive deletes stop here instead of running for hours.
const MAX_DELETE: usize = 50_000;
const MAX_DEPTH: usize = 64;
const LIST_TIMEOUT: Duration = Duration::from_secs(60);
const DELETE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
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
    /// Reads directories in batches. The listing of `SftpSession` holds every
    /// name before it returns, however many the server sends.
    directories: RawSftpSession,
    connection: SshConnection,
}

fn config() -> Config {
    Config {
        request_timeout_secs: REQUEST_TIMEOUT_SECS,
        ..Config::default()
    }
}

fn no_sftp() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "The host does not offer file access (SFTP).",
    )
}

impl Sftp {
    pub async fn open(connection: SshConnection) -> Result<Self> {
        let stream = connection.open_subsystem("sftp").await?;
        let session = SftpSession::new_with_config(stream, config())
            .await
            .map_err(|_| no_sftp())?;
        let stream = connection.open_subsystem("sftp").await?;
        let directories = RawSftpSession::new_with_config(stream, config());
        directories.init().await.map_err(|_| no_sftp())?;
        Ok(Self {
            session,
            directories,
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
            let (names, truncated) = self.read_names(&path, MAX_ENTRIES).await?;
            let mut entries: Vec<Entry> = names
                .into_iter()
                .map(|(name, metadata)| Entry {
                    usable: path::is_component(&name) && !name.contains('\u{fffd}'),
                    kind: kind(&metadata),
                    size: metadata.size,
                    modified: metadata.mtime,
                    mode: metadata.permissions.map(|mode| mode & 0o7777),
                    name,
                })
                .collect();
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
        tokio::time::timeout(DELETE_TIMEOUT, self.delete_tree(directory, name))
            .await
            .map_err(|_| {
                Error::new(
                    ErrorCode::Timeout,
                    "Deleting took too long and stopped. Some items were removed.",
                )
            })?
    }

    async fn delete_tree(&self, directory: &str, name: &str) -> Result<()> {
        // Every path below is this one plus names that were seen as real
        // directories, so its canonical form must stay the same.
        let base = self
            .session
            .canonicalize(directory)
            .await
            .map_err(|e| self.failed(&e))?
            .to_string();
        let root = child(&base, name)?;
        // Directories are visited twice: to list them, then to remove them.
        let mut stack = vec![(root, 0_usize, false)];
        let mut seen = 0;
        while let Some((path, depth, emptied)) = stack.pop() {
            self.same_parent(&path).await?;
            if emptied {
                self.session
                    .remove_dir(path)
                    .await
                    .map_err(|e| self.failed(&e))?;
                continue;
            }
            if depth > MAX_DEPTH {
                return Err(too_large());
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
            let budget = MAX_DELETE.saturating_sub(seen);
            let (names, truncated) = self.read_names(&path, budget).await?;
            if truncated {
                return Err(too_large());
            }
            seen += names.len();
            stack.push((path.clone(), depth, true));
            for (name, _) in names {
                stack.push((child(&path, &name)?, depth + 1, false));
            }
        }
        Ok(())
    }

    /// Stops when a directory on the way to `path` turned into a link, or
    /// moved, after it was looked at: removing through it would delete
    /// outside the chosen folder. SFTP has no operations relative to an open
    /// directory, so a short window remains between this check and the
    /// removal.
    async fn same_parent(&self, path: &str) -> Result<()> {
        let Some((parent, _)) = path::parent(path) else {
            return Ok(());
        };
        let canonical = self
            .session
            .canonicalize(parent)
            .await
            .map_err(|e| self.failed(&e))?;
        if canonical.as_str() == parent {
            Ok(())
        } else {
            Err(Error::new(
                ErrorCode::Conflict,
                "A folder changed while it was being deleted, so deleting stopped. Some items were removed.",
            ))
        }
    }

    /// Up to `limit` names in `path`, without `.` and `..`, and whether there
    /// were more. Reads in batches and stops there, so a server cannot make
    /// this hold a listing of any size.
    async fn read_names(
        &self,
        path: &str,
        limit: usize,
    ) -> Result<(Vec<(String, Metadata)>, bool)> {
        let handle = self
            .directories
            .opendir(path)
            .await
            .map_err(|e| self.failed(&e))?
            .handle;
        let mut names = Vec::new();
        let outcome = loop {
            match self.directories.readdir(handle.clone()).await {
                // Servers end with EOF; an empty batch would never end.
                Ok(batch) if batch.files.is_empty() => break Ok(false),
                Ok(batch) => {
                    if collect(&mut names, batch.files, limit) {
                        break Ok(true);
                    }
                }
                Err(SftpError::Status(status)) if status.status_code == StatusCode::Eof => {
                    break Ok(false);
                }
                Err(error) => break Err(self.failed(&error)),
            }
        };
        let _ = self.directories.close(handle).await;
        outcome.map(|truncated| (names, truncated))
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

/// Adds one batch of names to `names`. Returns `true`, and stops, once
/// there are more than `limit`.
fn collect(names: &mut Vec<(String, Metadata)>, batch: Vec<File>, limit: usize) -> bool {
    for file in batch {
        let name = file.filename.to_string();
        if name == "." || name == ".." {
            continue;
        }
        if names.len() >= limit {
            return true;
        }
        names.push((name, file.attrs));
    }
    false
}

fn too_large() -> Error {
    Error::new(
        ErrorCode::LimitExceeded,
        "This folder is too large to delete here. Some items were removed.",
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(names: &[&str]) -> Vec<File> {
        names
            .iter()
            .map(|name| File {
                filename: (*name).into(),
                longname: String::new(),
                attrs: Metadata::default(),
            })
            .collect()
    }

    #[test]
    fn listings_stop_at_the_limit() {
        let mut names = Vec::new();
        assert!(!collect(&mut names, batch(&[".", "..", "a", "b"]), 3));
        assert!(collect(&mut names, batch(&["c", "d", "e"]), 3));
        let kept: Vec<_> = names.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(kept, ["a", "b", "c"]);
        let mut none = Vec::new();
        assert!(collect(&mut none, batch(&["x"]), 0));
        assert!(none.is_empty());
    }
}
