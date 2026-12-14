//! Local persistence: SQLite with monotonic migrations. Record payloads are
//! sealed by the vault before they get here.

mod library;
mod store;
mod sync;

pub use library::{SealedLibrary, record_context};
pub use store::{RecordRow, Store};
pub use sync::{ConflictRow, LogEntry, RemoteCursor, StoredRecord, SyncTx};
