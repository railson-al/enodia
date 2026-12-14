//! SSH transport: host verification, authentication, shells and channels.

pub mod config;
mod connection;
pub mod keys;

pub use connection::{
    Auth, ChannelStream, ConnectOptions, ExecOutput, SshConnection, Stage, Target, WeakConnection,
};
