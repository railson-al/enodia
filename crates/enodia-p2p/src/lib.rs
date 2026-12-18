//! Sync between devices without a server, over Iroh (QUIC).
//!
//! The transport adds no trust: it carries the same envelopes as the server
//! and the engine checks every one of them. An endpoint uses the signing key
//! of its device, so whoever connects is a member of the group or is refused
//! before anything is read.
//!
//! Nothing here contacts public infrastructure: no relay, discovery service,
//! public DNS resolver or port mapping, unless the user names a relay.

mod address;
mod endpoint;
mod gate;
mod node;
mod pairing;
mod wire;

pub use address::{Address, Relay};
pub use node::{Node, NodeEvent, Progress};
pub use pairing::{PairingChannel, PairingEnd, PairingHost, connect as pairing_connect};
