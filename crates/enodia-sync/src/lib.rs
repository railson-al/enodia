//! End-to-end encrypted sync (ADR-004).
//!
//! [`SyncEngine`] owns the causal history and encryption. Transports only
//! move opaque envelopes: the server and peer-to-peer use the same engine.

mod engine;
mod library;
pub mod pairing;
mod remote;
mod state;

pub use engine::{Conflict, ConflictVersion, IngestReport, SyncEngine, SyncStatus};
pub use library::SyncedLibrary;
pub use remote::{Remote, SyncReport, sync};
pub use state::{DeviceIdentity, Member, Welcome};
