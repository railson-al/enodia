//! One request per stream: the request ends the sending side, the answer ends
//! the other. Both have a size limit and a deadline.

use std::{net::SocketAddr, time::Duration};

use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{Envelope, api::Page, from_bytes, limits, to_bytes};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

pub(crate) const ALPN: &[u8] = b"enodia/sync/1";
const DEADLINE: Duration = Duration::from_secs(45);

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    /// Where the devices that the sender knows were last seen, itself included.
    Hello(Vec<(Uuid, Vec<SocketAddr>)>),
    Pull(u64),
    Push(Vec<Envelope>),
}

/// Only the code of an error travels, so nothing local can leak in its text.
#[derive(Serialize, Deserialize)]
pub(crate) enum Answer {
    Hello(Vec<(Uuid, Vec<SocketAddr>)>),
    Page(Page),
    Stored,
    Failed(ErrorCode),
}

pub(crate) fn protocol_error() -> Error {
    Error::new(
        ErrorCode::Unsupported,
        "The other device sent something this version does not understand.",
    )
}

fn dropped() -> Error {
    Error::new(
        ErrorCode::Disconnected,
        "The connection to the other device ended.",
    )
}

pub(crate) async fn write<T: Serialize>(stream: &mut SendStream, message: &T) -> Result<()> {
    let bytes = to_bytes(message)?;
    let send = async {
        stream.write_all(&bytes).await.map_err(|_| dropped())?;
        stream.finish().map_err(|_| dropped())
    };
    tokio::time::timeout(DEADLINE, send)
        .await
        .map_err(|_| dropped())?
}

pub(crate) async fn read<T: DeserializeOwned>(stream: &mut RecvStream) -> Result<T> {
    let bytes = tokio::time::timeout(DEADLINE, stream.read_to_end(limits::BODY))
        .await
        .map_err(|_| dropped())?
        .map_err(|_| dropped())?;
    from_bytes(&bytes).map_err(|_| protocol_error())
}

pub(crate) async fn call(connection: &Connection, request: &Request) -> Result<Answer> {
    let exchange = async {
        let (mut send, mut receive) = connection.open_bi().await.map_err(|_| dropped())?;
        write(&mut send, request).await?;
        read(&mut receive).await
    };
    match tokio::time::timeout(DEADLINE, exchange)
        .await
        .map_err(|_| dropped())??
    {
        Answer::Failed(code) => Err(Error::new(
            code,
            match code {
                ErrorCode::PermissionDenied => "The other device was revoked.",
                _ => "The other device could not complete the sync.",
            },
        )),
        answer => Ok(answer),
    }
}
