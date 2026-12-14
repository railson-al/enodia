//! Mailboxes where two devices exchange an encrypted handshake. The server
//! sees neither the code nor what they say.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use enodia_core::{Error, ErrorCode, Result};
use tokio::sync::Notify;

pub const LIFE: Duration = Duration::from_secs(600);
const BOXES: usize = 32;
const MESSAGES: usize = 32;
pub const MESSAGE: usize = 70_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Host,
    Guest,
}

struct Mailbox {
    expires: Instant,
    host: Mutex<Vec<Vec<u8>>>,
    guest: Mutex<Vec<Vec<u8>>>,
    changed: Notify,
}

impl Mailbox {
    fn from(&self, side: Side) -> &Mutex<Vec<Vec<u8>>> {
        match side {
            Side::Host => &self.host,
            Side::Guest => &self.guest,
        }
    }
}

#[derive(Default)]
pub struct Mailboxes(Mutex<HashMap<String, Arc<Mailbox>>>);

fn gone() -> Error {
    Error::new(
        ErrorCode::NotFound,
        "This pairing code is not valid or expired.",
    )
}

impl Mailboxes {
    /// Only registered devices can open one, which keeps strangers from
    /// using the server to exchange messages.
    pub fn open(&self, id: &str) -> Result<()> {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::invalid("The message could not be read."));
        }
        let now = Instant::now();
        let mut boxes = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        boxes.retain(|_, mailbox| mailbox.expires > now);
        if boxes.contains_key(id) || boxes.len() >= BOXES {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "Too many pairings in progress. Try again later.",
            ));
        }
        boxes.insert(
            id.to_owned(),
            Arc::new(Mailbox {
                expires: now + LIFE,
                host: Mutex::default(),
                guest: Mutex::default(),
                changed: Notify::new(),
            }),
        );
        Ok(())
    }

    pub fn close(&self, id: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }

    fn get(&self, id: &str) -> Result<Arc<Mailbox>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .filter(|mailbox| mailbox.expires > Instant::now())
            .cloned()
            .ok_or_else(gone)
    }

    pub fn send(&self, id: &str, from: Side, message: Vec<u8>) -> Result<()> {
        let mailbox = self.get(id)?;
        let mut queue = mailbox
            .from(from)
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if message.len() > MESSAGE || queue.len() >= MESSAGES {
            return Err(Error::new(
                ErrorCode::LimitExceeded,
                "This pairing sent too much data.",
            ));
        }
        queue.push(message);
        drop(queue);
        mailbox.changed.notify_waiters();
        Ok(())
    }

    /// Message `index` written by `from`, or `None` if it did not arrive
    /// within `wait`.
    pub async fn receive(
        &self,
        id: &str,
        from: Side,
        index: usize,
        wait: Duration,
    ) -> Result<Option<Vec<u8>>> {
        let mailbox = self.get(id)?;
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let changed = mailbox.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let found = mailbox
                .from(from)
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(index)
                .cloned();
            if found.is_some() {
                return Ok(found);
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                // Tells an ended pairing from a slow one.
                self.get(id)?;
                return Ok(None);
            }
        }
    }
}
