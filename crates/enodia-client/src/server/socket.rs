use std::time::Duration;

use enodia_core::{Error, ErrorCode, Result};
use futures_util::{SinkExt, StreamExt};
use reqwest::Upgraded;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        protocol::{Role, WebSocketConfig},
    },
};

const FRAME: usize = 64 * 1024;
/// The server pings every 30 seconds.
pub(super) const SILENCE: Duration = Duration::from_secs(90);

pub(crate) struct Socket(pub WebSocketStream<Upgraded>);

fn lost() -> Error {
    Error::new(
        ErrorCode::Disconnected,
        "The connection to your server was lost.",
    )
}

impl Socket {
    pub(super) async fn new(stream: Upgraded) -> Self {
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 * FRAME))
            .max_frame_size(Some(2 * FRAME));
        Self(WebSocketStream::from_raw_socket(stream, Role::Client, Some(config)).await)
    }

    pub async fn send_json<T: serde::Serialize>(&mut self, value: &T) -> Result<()> {
        let text = serde_json::to_string(value)
            .map_err(|_| Error::internal("Could not encode the message."))?;
        self.0
            .send(Message::Text(text.into()))
            .await
            .map_err(|_| lost())
    }

    pub async fn receive_json<T: serde::de::DeserializeOwned>(&mut self) -> Result<T> {
        loop {
            let message = tokio::time::timeout(SILENCE, self.0.next()).await;
            match message {
                Ok(Some(Ok(Message::Text(text)))) => {
                    return serde_json::from_str(&text).map_err(|_| lost());
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
                _ => return Err(lost()),
            }
        }
    }

    /// Binary messages as a byte stream. Dropping it closes the socket.
    pub fn into_stream(self) -> DuplexStream {
        let (near, far) = tokio::io::duplex(FRAME);
        let (mut reader, mut writer) = tokio::io::split(far);
        let (mut sink, mut source) = self.0.split();
        tokio::spawn(async move {
            let up = async {
                let mut buffer = vec![0; 32 * 1024];
                loop {
                    let length = match reader.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(length) => length,
                    };
                    let message = Message::Binary(buffer[..length].to_vec().into());
                    if sink.send(message).await.is_err() {
                        return;
                    }
                }
                let _ = sink.send(Message::Close(None)).await;
            };
            let down = async {
                while let Ok(Some(Ok(message))) = tokio::time::timeout(SILENCE, source.next()).await
                {
                    match message {
                        Message::Binary(data) => {
                            if writer.write_all(&data).await.is_err() {
                                return;
                            }
                        }
                        // The library answers pings on its own.
                        Message::Ping(_) | Message::Pong(_) => {}
                        _ => return,
                    }
                }
            };
            tokio::select! {
                () = up => {}
                () = down => {}
            }
        });
        near
    }
}
