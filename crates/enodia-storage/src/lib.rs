//! Local persistence: SQLite with monotonic migrations. Record payloads are
//! sealed by the vault before they get here.

mod library;
mod store;

pub use library::SealedLibrary;
pub use store::{RecordRow, Store};
