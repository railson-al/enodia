//! Enodia domain, use cases and ports.
//!
//! This crate never depends on Tauri, React, Axum or any infrastructure
//! adapter. Adapters implement the traits in [`ports`].

pub mod domain;
pub mod error;
pub mod library;
pub mod ports;

pub use error::{Error, ErrorCode, Result};
