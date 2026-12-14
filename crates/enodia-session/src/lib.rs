//! Session lifecycle: one supervisor task per session, a bounded replay
//! buffer and reconnection. Transports plug in through [`Connector`].

mod ring;
mod supervisor;

pub use ring::{Frame, Subscription};
pub use supervisor::{
    Connector, Progress, ReconnectPolicy, Session, SessionConfig, SessionState, Size,
};
