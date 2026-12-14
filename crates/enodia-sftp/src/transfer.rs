use std::path::Path;

use enodia_core::{Error, ErrorCode, Result};
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{EntryKind, Sftp, disconnected, exists, kind, parent};

/// One buffer per transfer, whatever the file size.
const CHUNK: usize = 256 * 1024;

/// Receives `(bytes done, total size if known)`.
pub type OnProgress<'a> = &'a (dyn Fn(u64, Option<u64>) + Send + Sync);

fn local_failed(error: &std::io::Error) -> Error {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => Error::new(
            ErrorCode::NotFound,
            "The local file or folder no longer exists.",
        ),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            Error::storage("There is not enough space on this computer.")
        }
        ErrorKind::AlreadyExists => exists(),
        _ => Error::new(
            ErrorCode::PermissionDenied,
            "The local file could not be accessed.",
        ),
    }
}

impl Sftp {
    /// Downloads into a temporary file next to `target` and renames it when
    /// complete, so a cancelled or failed download leaves nothing behind.
    pub async fn download(
        &self,
        remote: &str,
        target: &Path,
        overwrite: bool,
        progress: OnProgress<'_>,
        cancel: &CancellationToken,
    ) -> Result<()> {
        if !overwrite && target.symlink_metadata().is_ok() {
            return Err(exists());
        }
        // Follows links: reading what the user selected is not destructive.
        // Checked before opening, because opening a FIFO would block.
        let metadata = self
            .session
            .metadata(remote)
            .await
            .map_err(|e| self.failed(&e))?;
        if kind(&metadata) != EntryKind::File {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Only regular files can be transferred.",
            ));
        }
        let mut source = self
            .session
            .open(remote)
            .await
            .map_err(|e| self.failed(&e))?;
        let directory = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut builder = tempfile::Builder::new();
        builder.prefix(".enodia-").suffix(".part");
        // The umask applies, as for any file the user creates.
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o666))
        };
        let temporary = builder
            .tempfile_in(directory)
            .map_err(|e| local_failed(&e))?;
        let file = temporary.reopen().map_err(|e| local_failed(&e))?;
        let mut file = tokio::fs::File::from_std(file);
        self.copy(
            &mut source,
            &mut file,
            metadata.size,
            progress,
            cancel,
            Side::Remote,
        )
        .await?;
        file.sync_all().await.map_err(|e| local_failed(&e))?;
        drop(file);
        let _ = source.close().await;
        if overwrite {
            temporary.persist(target)
        } else {
            temporary.persist_noclobber(target)
        }
        .map(drop)
        .map_err(|e| local_failed(&e.error))
    }

    /// Uploads to a temporary name beside `remote` and renames it when done.
    pub async fn upload(
        &self,
        local: &Path,
        remote: &str,
        overwrite: bool,
        progress: OnProgress<'_>,
        cancel: &CancellationToken,
    ) -> Result<()> {
        let mut source = tokio::fs::File::open(local)
            .await
            .map_err(|e| local_failed(&e))?;
        let metadata = source.metadata().await.map_err(|e| local_failed(&e))?;
        if !metadata.is_file() {
            return Err(Error::new(
                ErrorCode::Unsupported,
                "Only regular files can be transferred.",
            ));
        }
        let existing = self.lookup(remote).await?;
        if let Some(existing) = &existing {
            match kind(existing) {
                _ if !overwrite => return Err(exists()),
                EntryKind::File => {}
                EntryKind::Symlink => {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        "The destination is a link. Delete it or upload to the real location.",
                    ));
                }
                _ => {
                    return Err(Error::new(
                        ErrorCode::Conflict,
                        "The destination is not a file.",
                    ));
                }
            }
        }
        let (directory, _) =
            parent(remote).ok_or_else(|| Error::invalid("This name cannot be used."))?;
        let temporary = crate::child(
            directory,
            &format!(".enodia-{}.part", Uuid::new_v4().simple()),
        )?;
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let mut file = self
            .session
            .open_with_flags(temporary.as_str(), flags)
            .await
            .map_err(|e| self.failed(&e))?;
        let finish = async {
            let total = Some(metadata.len());
            self.copy(&mut source, &mut file, total, progress, cancel, Side::Local)
                .await?;
            if let Some(mode) = existing.as_ref().and_then(|m| m.permissions) {
                // Replacing a file keeps its permissions, e.g. a script's +x.
                let attributes = FileAttributes {
                    permissions: Some(mode & 0o777),
                    ..FileAttributes::empty()
                };
                file.set_metadata(attributes)
                    .await
                    .map_err(|e| self.failed(&e))?;
            }
            file.sync_all().await.map_err(|e| self.failed(&e))?;
            file.shutdown().await.map_err(|_| self.interrupted())?;
            self.put_in_place(&temporary, remote, existing.is_some())
                .await
        };
        let result = finish.await;
        if result.is_err() {
            let _ = self.session.remove_file(temporary).await;
        }
        result
    }

    async fn put_in_place(&self, temporary: &str, target: &str, replace: bool) -> Result<()> {
        if !replace {
            // SFTP renames do not replace, but not every server complies.
            self.refuse_existing(target).await?;
            return self
                .session
                .rename(temporary, target)
                .await
                .map_err(|e| self.failed(&e));
        }
        let replaced = self
            .session
            .posix_rename(temporary, target)
            .await
            .map_err(|e| self.failed(&e))?;
        if replaced {
            return Ok(());
        }
        // Without the extension the old file has to move away first. It is
        // kept until the new one is in place.
        let backup = format!("{temporary}.old");
        self.session
            .rename(target, backup.as_str())
            .await
            .map_err(|e| self.failed(&e))?;
        if let Err(error) = self.session.rename(temporary, target).await {
            let _ = self.session.rename(backup.as_str(), target).await;
            return Err(self.failed(&error));
        }
        let _ = self.session.remove_file(backup).await;
        Ok(())
    }

    async fn copy<R, W>(
        &self,
        source: &mut R,
        target: &mut W,
        total: Option<u64>,
        progress: OnProgress<'_>,
        cancel: &CancellationToken,
        reading: Side,
    ) -> Result<()>
    where
        R: AsyncRead + Unpin,
        W: AsyncWrite + Unpin,
    {
        let work = async {
            let mut buffer = vec![0; CHUNK];
            let mut done = 0;
            progress(0, total);
            loop {
                let read = source.read(&mut buffer).await;
                let read = read.map_err(|e| self.io_failed(&e, reading))?;
                let Some(data) = buffer.get(..read).filter(|data| !data.is_empty()) else {
                    break;
                };
                let written = target.write_all(data).await;
                written.map_err(|e| self.io_failed(&e, reading.other()))?;
                done += read as u64;
                progress(done, total);
            }
            let flushed = target.flush().await;
            flushed.map_err(|e| self.io_failed(&e, reading.other()))?;
            // A file that shrank or a server that stopped early.
            if total.is_some_and(|total| done < total) {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    "The file changed during the transfer. Try again.",
                ));
            }
            Ok(())
        };
        tokio::select! {
            () = cancel.cancelled() => Err(Error::cancelled()),
            result = work => result,
        }
    }

    fn io_failed(&self, error: &std::io::Error, side: Side) -> Error {
        match side {
            Side::Local => local_failed(error),
            Side::Remote => self.interrupted(),
        }
    }

    fn interrupted(&self) -> Error {
        if self.is_closed() {
            disconnected()
        } else {
            Error::new(
                ErrorCode::Storage,
                "The host stopped the transfer. Check its permissions and free space.",
            )
        }
    }
}

#[derive(Clone, Copy)]
enum Side {
    Local,
    Remote,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Local => Self::Remote,
            Self::Remote => Self::Local,
        }
    }
}
