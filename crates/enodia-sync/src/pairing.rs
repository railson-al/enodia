//! Pairing: `Noise_XXpsk0` keyed by a one-use code, then a short code that
//! the user compares before the new device receives any key.

use std::fmt::Write as _;

use async_trait::async_trait;
use ed25519_dalek::{Signature, Signer, VerifyingKey};
use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::{Device, from_bytes, to_bytes};
use enodia_vault::{SecretKey, random_bytes};
use snow::{Builder, HandshakeState, TransportState};
use zeroize::Zeroizing;

use crate::state::{DeviceIdentity, Welcome, check_name};

const PATTERN: &str = "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"enodia/pairing/v1";
const PROOF: &[u8] = b"enodia/pairing/device/v1\0";
const CHUNK: usize = 60_000;
const WELCOME: usize = 1024 * 1024;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Ordered, reliable and untrusted message channel between both devices.
#[async_trait]
pub trait Channel: Send {
    async fn send(&mut self, message: Vec<u8>) -> Result<()>;
    async fn receive(&mut self) -> Result<Vec<u8>>;
}

fn failed() -> Error {
    Error::new(
        ErrorCode::AuthenticationFailed,
        "Pairing failed. Check the code and start again with a new one.",
    )
}

fn invalid_code() -> Error {
    Error::invalid("This is not a valid pairing code.")
}

/// 128 random bits. Whoever has it can ask to join, once.
#[derive(Clone)]
pub struct PairingCode(Zeroizing<[u8; 16]>);

impl PairingCode {
    pub fn generate() -> Result<Self> {
        Ok(Self(Zeroizing::new(random_bytes()?)))
    }

    /// Groups of Crockford base 32, easy to read aloud and type.
    pub fn reveal(&self) -> Zeroizing<String> {
        let value = u128::from_be_bytes(*self.0);
        let mut out = Zeroizing::new(String::with_capacity(32));
        for index in 0..26_u32 {
            if index > 0 && index % 5 == 0 {
                out.push('-');
            }
            let digit = (value >> (125 - 5 * index)) & 31;
            out.push(char::from(ALPHABET[usize::try_from(digit).unwrap_or(0)]));
        }
        out
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut value: u128 = 0;
        let mut count = 0;
        for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                c => c,
            };
            let digit = ALPHABET
                .iter()
                .position(|a| char::from(*a) == c)
                .ok_or_else(invalid_code)?;
            // 26 digits carry 130 bits; the first has only three.
            if count >= 26 || (count == 0 && digit > 7) {
                return Err(invalid_code());
            }
            value = (value << 5) | digit as u128;
            count += 1;
        }
        if count != 26 {
            return Err(invalid_code());
        }
        Ok(Self(Zeroizing::new(value.to_be_bytes())))
    }

    fn derive(&self, context: &str) -> Result<SecretKey> {
        let mut wide = Zeroizing::new([0; 32]);
        wide[..16].copy_from_slice(&*self.0);
        SecretKey::from_slice(&*wide)?.derive(context)
    }

    /// Key of the endpoint where the inviting device waits without a server.
    /// Both sides know it, so it proves nothing: the handshake still does.
    pub fn endpoint_key(&self) -> Result<SecretKey> {
        self.derive("enodia/pairing/endpoint/v1")
    }

    /// Where both devices meet. Reveals nothing about the code.
    pub fn mailbox(&self) -> Result<String> {
        let id = self.derive("enodia/pairing/mailbox/v1")?;
        Ok(id.as_bytes()[..16]
            .iter()
            .fold(String::new(), |mut out, byte| {
                let _ = write!(out, "{byte:02x}");
                out
            }))
    }
}

fn handshake(code: &PairingCode, initiator: bool) -> Result<HandshakeState> {
    let internal = |_| Error::internal("Pairing could not start.");
    let params = PATTERN
        .parse()
        .map_err(|_| Error::internal("Pairing could not start."))?;
    let keys = Builder::new(params).generate_keypair().map_err(internal)?;
    let private = Zeroizing::new(keys.private);
    let psk = code.derive("enodia/pairing/psk/v1")?;
    let params = PATTERN
        .parse()
        .map_err(|_| Error::internal("Pairing could not start."))?;
    let builder = Builder::new(params)
        .prologue(PROLOGUE)
        .and_then(|b| b.local_private_key(&private))
        .and_then(|b| b.psk(0, psk.as_bytes()))
        .map_err(internal)?;
    if initiator {
        builder.build_initiator()
    } else {
        builder.build_responder()
    }
    .map_err(internal)
}

/// Encrypted messages after the handshake, with the code both users compare.
struct Secure<C> {
    channel: C,
    transport: TransportState,
    hash: Vec<u8>,
}

impl<C: Channel> Secure<C> {
    async fn handshake(code: &PairingCode, initiator: bool, mut channel: C) -> Result<Self> {
        let mut state = handshake(code, initiator)?;
        let mut buffer = vec![0; 1024];
        while !state.is_handshake_finished() {
            if state.is_my_turn() {
                let length = state
                    .write_message(&[], &mut buffer)
                    .map_err(|_| failed())?;
                channel.send(buffer[..length].to_vec()).await?;
            } else {
                let message = channel.receive().await?;
                state
                    .read_message(&message, &mut buffer)
                    .map_err(|_| failed())?;
            }
        }
        let hash = state.get_handshake_hash().to_vec();
        Ok(Self {
            channel,
            transport: state.into_transport_mode().map_err(|_| failed())?,
            hash,
        })
    }

    fn short_code(&self) -> Result<String> {
        let digest = SecretKey::from_slice(&self.hash)?.derive("enodia/pairing/compare/v1")?;
        let bytes = digest.as_bytes();
        let value = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
        Ok(format!("{:03} {:03}", value / 1000, value % 1000))
    }

    async fn send(&mut self, plain: &[u8]) -> Result<()> {
        let count = plain.len().div_ceil(CHUNK).max(1);
        for (index, chunk) in plain.chunks(CHUNK).enumerate() {
            let mut framed = Zeroizing::new(vec![u8::from(index + 1 == count)]);
            framed.extend_from_slice(chunk);
            let mut out = vec![0; framed.len() + 16];
            let length = self
                .transport
                .write_message(&framed, &mut out)
                .map_err(|_| failed())?;
            out.truncate(length);
            self.channel.send(out).await?;
        }
        Ok(())
    }

    async fn receive(&mut self, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
        let mut out = Zeroizing::new(Vec::new());
        loop {
            let message = self.channel.receive().await?;
            let mut plain = Zeroizing::new(vec![0; message.len()]);
            let length = self
                .transport
                .read_message(&message, &mut plain)
                .map_err(|_| failed())?;
            let (last, chunk) = plain[..length].split_first().ok_or_else(failed)?;
            if out.len() + chunk.len() > limit {
                return Err(failed());
            }
            out.extend_from_slice(chunk);
            if *last == 1 {
                return Ok(out);
            }
        }
    }
}

/// A device that knows the code and waits for approval.
pub struct Request<C> {
    secure: Secure<C>,
    pub device: Device,
    pub name: String,
    /// Must be equal on both screens.
    pub short_code: String,
}

/// Inviting side. Any failure ends the invitation; the code is not reusable.
pub async fn invite<C: Channel>(code: &PairingCode, channel: C) -> Result<Request<C>> {
    let mut secure = Secure::handshake(code, false, channel).await?;
    let (device, name, proof): (Device, String, Vec<u8>) =
        from_bytes(&secure.receive(4096).await?).map_err(|_| failed())?;
    device.validate().map_err(|_| failed())?;
    check_name(&name).map_err(|_| failed())?;
    let key = VerifyingKey::from_bytes(&device.signing).map_err(|_| failed())?;
    let proof = Signature::from_slice(&proof).map_err(|_| failed())?;
    key.verify_strict(&[PROOF, &secure.hash].concat(), &proof)
        .map_err(|_| failed())?;
    Ok(Request {
        short_code: secure.short_code()?,
        secure,
        device,
        name,
    })
}

impl<C: Channel> Request<C> {
    pub async fn accept(mut self, welcome: &Welcome) -> Result<()> {
        let plain = Zeroizing::new(to_bytes(&Some(welcome))?);
        self.secure.send(&plain).await
    }

    pub async fn refuse(mut self) -> Result<()> {
        self.secure.send(&to_bytes(&None::<Welcome>)?).await
    }
}

/// The new device, waiting for the other one to approve it.
pub struct Joining<C> {
    secure: Secure<C>,
    pub short_code: String,
}

pub async fn join<C: Channel>(
    code: &PairingCode,
    identity: &DeviceIdentity,
    channel: C,
) -> Result<Joining<C>> {
    let mut secure = Secure::handshake(code, true, channel).await?;
    let proof = identity
        .signing_key()
        .sign(&[PROOF, &secure.hash].concat())
        .to_bytes()
        .to_vec();
    let hello = to_bytes(&(identity.device(), &identity.name, proof))?;
    secure.send(&hello).await?;
    Ok(Joining {
        short_code: secure.short_code()?,
        secure,
    })
}

impl<C: Channel> Joining<C> {
    pub async fn finish(mut self) -> Result<Welcome> {
        let plain = self.secure.receive(WELCOME).await?;
        from_bytes::<Option<Welcome>>(&plain)?.ok_or_else(|| {
            Error::new(
                ErrorCode::PermissionDenied,
                "The other device refused this one.",
            )
        })
    }
}
