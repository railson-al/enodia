//! Carries a pairing. The host listens with a key that both sides derive from
//! the one-use code, so the address and the code are all the user types.

use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use enodia_core::{Error, ErrorCode, Result};
use enodia_sync::pairing::{Channel, PairingCode};
use iroh::{
    Endpoint, SecretKey,
    endpoint::{Connection, Incoming, RecvStream, SendStream},
};
use tokio::{sync::Mutex, task::JoinSet};

use crate::{
    Address, Relay,
    endpoint::{bind, dial, places, port, unreachable},
    gate::Gate,
};

const ALPN: &[u8] = b"enodia/pairing/1";
const MESSAGE: usize = 65_535;
/// Until the first message of a device that connects.
const HANDSHAKE: Duration = Duration::from_secs(10);
const QUIC_HANDSHAKE: Duration = Duration::from_secs(5);
/// Connections that may be waiting for their first message.
const PENDING: usize = 16;
const PER_SOURCE: usize = 4;
const FAREWELL: Duration = Duration::from_secs(5);

fn ended() -> Error {
    Error::new(
        ErrorCode::Disconnected,
        "The other device ended the pairing.",
    )
}

/// Waits for the device that enters the code.
pub struct PairingHost {
    endpoint: Endpoint,
    relay: Option<Relay>,
    gate: Arc<Gate>,
    /// Connections waiting for their first message, side by side, so that a
    /// stranger who stalls holds nobody else up.
    pending: Mutex<JoinSet<Option<PairingChannel>>>,
}

impl PairingHost {
    pub async fn open(code: &PairingCode, listen: u16, relay: Option<Relay>) -> Result<Self> {
        let key = code.endpoint_key()?;
        Ok(Self {
            endpoint: bind(key.as_bytes(), listen, relay.as_ref(), ALPN).await?,
            relay,
            gate: Gate::new(PENDING, PER_SOURCE),
            pending: Mutex::default(),
        })
    }

    pub fn port(&self) -> u16 {
        port(&self.endpoint)
    }

    pub fn address(&self) -> Address {
        Address {
            places: places(&self.endpoint)
                .iter()
                .map(ToString::to_string)
                .collect(),
            relay: self.relay.clone(),
        }
    }

    /// The next device that connects and sends a first message. It proves
    /// the code with that message. Anyone can connect, so connections that
    /// send nothing never get here.
    pub async fn accept(&self) -> Result<PairingChannel> {
        let mut pending = self.pending.lock().await;
        loop {
            tokio::select! {
                incoming = self.endpoint.accept() => {
                    let incoming = incoming.ok_or_else(ended)?;
                    if let Some((incoming, pass)) = self.gate.admit(incoming) {
                        pending.spawn(async move {
                            let _pass = pass;
                            tokio::time::timeout(HANDSHAKE, first_message(incoming))
                                .await
                                .ok()
                                .flatten()
                        });
                    }
                }
                Some(done) = pending.join_next() => {
                    if let Ok(Some(channel)) = done {
                        return Ok(channel);
                    }
                }
            }
        }
    }

    /// Frees the port for the sync that follows. Closing an endpoint ends its
    /// connections; only dropping it releases the socket.
    pub async fn close(self) {
        self.endpoint.close().await;
    }
}

async fn first_message(incoming: Incoming) -> Option<PairingChannel> {
    let connection = tokio::time::timeout(QUIC_HANDSHAKE, incoming)
        .await
        .ok()?
        .ok()?;
    let (send, mut receive) = connection.accept_bi().await.ok()?;
    let first = read_message(&mut receive).await.ok()?;
    Some(PairingChannel {
        connection,
        send,
        receive,
        endpoint: None,
        first: Some(first),
    })
}

async fn read_message(receive: &mut RecvStream) -> Result<Vec<u8>> {
    let mut length = [0; 4];
    receive.read_exact(&mut length).await.map_err(|_| ended())?;
    let length = usize::try_from(u32::from_be_bytes(length)).unwrap_or(usize::MAX);
    if length > MESSAGE {
        return Err(ended());
    }
    let mut message = vec![0; length];
    receive
        .read_exact(&mut message)
        .await
        .map_err(|_| ended())?;
    Ok(message)
}

/// Reaches the device that shows `code`.
pub async fn connect(code: &PairingCode, address: &Address) -> Result<PairingChannel> {
    let host = SecretKey::from_bytes(code.endpoint_key()?.as_bytes()).public();
    let own = SecretKey::generate();
    let endpoint = bind(&own.to_bytes(), 0, address.relay.as_ref(), ALPN).await?;
    let work = async {
        let connection = dial(&endpoint, host.as_bytes(), address, ALPN).await?;
        let (send, receive) = connection.open_bi().await.map_err(|_| ended())?;
        Ok::<_, Error>((connection, send, receive))
    };
    match work.await {
        Ok((connection, send, receive)) => Ok(PairingChannel {
            connection,
            send,
            receive,
            endpoint: Some(endpoint),
            first: None,
        }),
        Err(_) => {
            endpoint.close().await;
            Err(Error::new(
                unreachable().code,
                "The other device did not answer. Check the address and the code, that both are on the same network and that a firewall allows this UDP port.",
            ))
        }
    }
}

pub struct PairingChannel {
    connection: Connection,
    send: SendStream,
    receive: RecvStream,
    endpoint: Option<Endpoint>,
    /// Read by the host before it handed the channel over.
    first: Option<Vec<u8>>,
}

impl PairingChannel {
    /// A handle that outlives the channel, to wait until the last message got
    /// to the other side.
    pub fn connection(&self) -> PairingEnd {
        PairingEnd(self.connection.clone())
    }
}

pub struct PairingEnd(Connection);

impl PairingEnd {
    /// Consumes the handle: the port stays in use while one exists.
    pub async fn delivered(self) {
        let _ = tokio::time::timeout(FAREWELL, self.0.closed()).await;
    }
}

impl Drop for PairingChannel {
    fn drop(&mut self) {
        // The joining side reads last, so it is the one that hangs up.
        if let Some(endpoint) = self.endpoint.take() {
            self.connection.close(0_u32.into(), b"");
            tokio::spawn(async move { endpoint.close().await });
        }
    }
}

#[async_trait]
impl Channel for PairingChannel {
    async fn send(&mut self, message: Vec<u8>) -> Result<()> {
        let length = u32::try_from(message.len()).map_err(|_| ended())?;
        let framed = [&length.to_be_bytes()[..], &message].concat();
        self.send.write_all(&framed).await.map_err(|_| ended())
    }

    async fn receive(&mut self) -> Result<Vec<u8>> {
        match self.first.take() {
            Some(message) => Ok(message),
            None => read_message(&mut self.receive).await,
        }
    }
}
