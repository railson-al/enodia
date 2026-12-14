//! Self-hosted Enodia server. In its default mode it stores envelopes it
//! cannot decrypt; the relay and managed sessions are separate opt-ins.

mod app;
mod config;
mod destinations;
mod limits;
mod managed;
mod pairing;
mod relay;
mod store;

use std::{net::SocketAddr, sync::Arc};

pub use app::App;
pub use config::Config;
pub use destinations::Destinations;
use enodia_core::{Error, Result};
pub use store::ServerStore;
use tokio::net::TcpListener;

/// Serves until `stop` resolves, then ends the open channels.
pub async fn serve(
    app: Arc<App>,
    listener: TcpListener,
    stop: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let service = app
        .router()
        .into_make_service_with_connect_info::<SocketAddr>();
    let result = tokio::select! {
        result = async { axum::serve(listener, service).await } => {
            result.map_err(|_| Error::internal("The server stopped unexpectedly."))
        }
        () = stop => Ok(()),
    };
    app.closing.cancel();
    result
}
