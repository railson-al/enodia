//! Traits implemented by infrastructure adapters.

use async_trait::async_trait;
use bytes::Bytes;
use tokio::sync::mpsc;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Error, Result, domain::RecordKind};

/// A decrypted library record.
pub struct Record {
    pub kind: RecordKind,
    pub id: Uuid,
    pub payload: Zeroizing<Vec<u8>>,
}

/// A write to apply. A batch of changes is committed atomically, together
/// with its outbox entries when sync is enabled.
pub enum Change {
    Put(Record),
    Delete { kind: RecordKind, id: Uuid },
}

/// Encrypted, transactional store of library records.
#[async_trait]
pub trait RecordRepository: Send + Sync {
    async fn list(&self, kind: RecordKind) -> Result<Vec<Record>>;
    async fn get(&self, kind: RecordKind, id: Uuid) -> Result<Option<Record>>;
    async fn commit(&self, changes: Vec<Change>) -> Result<()>;
}

/// Input towards a terminal transport.
#[derive(Debug)]
pub enum TransportInput {
    Data(Bytes),
    Resize { cols: u16, rows: u16 },
    Close,
}

/// Output from a terminal transport. `Closed` is always the last event.
#[derive(Debug)]
pub enum TransportEvent {
    Data(Bytes),
    Closed {
        exit_code: Option<u32>,
        /// `None` means an orderly exit of the remote or local shell.
        error: Option<Error>,
    },
}

/// Both ends are bounded channels, so a slow consumer slows the producer.
/// Dropping the handle must terminate the transport and free its resources.
pub struct TerminalTransport {
    pub input: mpsc::Sender<TransportInput>,
    pub output: mpsc::Receiver<TransportEvent>,
}

pub const TRANSPORT_QUEUE: usize = 64;
