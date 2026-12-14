//! Optional tmux persistence on the host. Enodia only touches sessions it
//! named itself, and never installs tmux.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use enodia_core::{Error, ErrorCode, Result, ports::TerminalTransport};
use enodia_session::Size;
use enodia_ssh::SshConnection;
use serde::Serialize;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::Client;

const PREFIX: &str = "enodia-";
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_OUTPUT: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TmuxSession {
    pub name: String,
    /// Seconds since the Unix epoch, by the host's clock.
    pub created: u64,
    pub attached: bool,
}

pub(crate) fn new_name() -> String {
    let id = Uuid::new_v4().simple().to_string();
    format!("{PREFIX}{}", id.get(..12).unwrap_or(&id))
}

/// Names go into a remote command line, so only generated ones are accepted.
pub(crate) fn validate(name: &str) -> Result<()> {
    let valid = name.strip_prefix(PREFIX).is_some_and(|id| {
        id.len() == 12 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    });
    if valid {
        Ok(())
    } else {
        Err(Error::invalid("This tmux session name is not valid."))
    }
}

/// Runs under `sh` whatever the login shell is. Non-interactive logins often
/// miss the directories where package managers put tmux.
fn command(script: &str) -> String {
    format!("sh -c 'PATH=\"$PATH:/usr/local/bin:/opt/homebrew/bin\"; {script}'")
}

const MISSING: u32 = 127;

fn not_installed() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "tmux is not installed on this host. Install it there, or set the host to Direct.",
    )
}

pub(crate) struct TmuxTarget {
    name: String,
    /// Set once the session should already exist, so that attaching to a
    /// missing one is reported instead of silently starting over.
    expected: AtomicBool,
}

impl TmuxTarget {
    pub fn new(name: String, expected: bool) -> Self {
        Self {
            name,
            expected: AtomicBool::new(expected),
        }
    }

    pub async fn open(&self, connection: &SshConnection, size: Size) -> Result<TerminalTransport> {
        let name = &self.name;
        let check = command(&format!(
            "command -v tmux >/dev/null 2>&1 || exit {MISSING}; tmux has-session -t ={name} 2>/dev/null"
        ));
        let exists = match connection
            .exec(&check, MAX_OUTPUT, TIMEOUT)
            .await?
            .exit_code
        {
            Some(0) => true,
            Some(MISSING) => return Err(not_installed()),
            _ => false,
        };
        if !exists && self.expected.swap(false, Ordering::Relaxed) {
            return Err(Error::new(
                ErrorCode::NotFound,
                "The tmux session is no longer running on the host. Reconnecting starts a new one.",
            ));
        }
        let script = if exists {
            format!("exec tmux attach-session -t ={name}")
        } else {
            format!("exec tmux new-session -s {name}")
        };
        let transport = connection
            .open_shell(size.cols, size.rows, Some(&command(&script)))
            .await?;
        self.expected.store(true, Ordering::Relaxed);
        Ok(transport)
    }
}

fn parse(output: &[u8]) -> Vec<TmuxSession> {
    String::from_utf8_lossy(output)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let name = fields.next()?;
            validate(name).ok()?;
            Some(TmuxSession {
                name: name.to_owned(),
                created: fields.next()?.parse().ok()?,
                attached: fields.next()? != "0",
            })
        })
        .collect()
}

impl Client {
    /// Sessions Enodia left running on the host, from any device.
    pub async fn tmux_sessions(
        &self,
        host_id: Uuid,
        password: Option<Zeroizing<String>>,
    ) -> Result<Vec<TmuxSession>> {
        let connection = self.connection(host_id, password).await?;
        let list = command(&format!(
            "command -v tmux >/dev/null 2>&1 || exit {MISSING}; tmux list-sessions -F \"#{{session_name}} #{{session_created}} #{{session_attached}}\" 2>/dev/null"
        ));
        let output = connection.exec(&list, MAX_OUTPUT, TIMEOUT).await?;
        if output.exit_code == Some(MISSING) {
            return Err(not_installed());
        }
        Ok(parse(&output.stdout))
    }

    /// Ends a session and the programs running in it.
    pub async fn end_tmux_session(&self, host_id: Uuid, name: &str) -> Result<()> {
        validate(name)?;
        let connection = self.connection(host_id, None).await?;
        let kill = command(&format!("tmux kill-session -t ={name}"));
        match connection.exec(&kill, MAX_OUTPUT, TIMEOUT).await?.exit_code {
            Some(0) => Ok(()),
            _ => Err(Error::not_found("tmux session")),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_generated_names_reach_the_shell() {
        validate(&new_name()).unwrap();
        for bad in [
            "",
            "enodia-",
            "main",
            "enodia-0123456789ab;id",
            "enodia-0123456789aG",
            "enodia-$(id)abcdef",
        ] {
            assert!(validate(bad).is_err(), "{bad}");
        }
        let out = parse(b"main 1 0\nenodia-0123456789ab 1700000000 1\nenodia-`id` 1 1\nenodia-0123456789ac x 1\n");
        assert_eq!(out.len(), 1);
        assert!(out[0].attached);
    }
}
