use std::{fmt, net::SocketAddr, str::FromStr};

use enodia_core::{Error, ErrorCode, Result};
use enodia_protocol::api::audience;
use iroh::{EndpointAddr, EndpointId, RelayUrl, TransportAddr};

/// Addresses of one device, shown, accepted and exchanged.
pub(crate) const PLACES: usize = 16;
const RELAY: &str = "relay=";

/// A relay the user runs or chose. It forwards encrypted traffic only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay(pub(crate) RelayUrl);

impl FromStr for Relay {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let text = text.trim();
        // The same rule as servers: TLS, except on this computer.
        audience(text).map_err(|_| Error::invalid("Enter the relay address as https://host."))?;
        text.parse()
            .map(Self)
            .map_err(|_| Error::invalid("Enter the relay address as https://host."))
    }
}

impl fmt::Display for Relay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.as_str().trim_end_matches('/'))
    }
}

/// Where a device may be: `host:port` places and an optional relay. The text
/// form is what one screen shows and the other one accepts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Address {
    pub places: Vec<String>,
    pub relay: Option<Relay>,
}

fn invalid() -> Error {
    Error::invalid("Enter the address of the other device, for example 192.168.0.10:41000.")
}

fn is_place(text: &str) -> bool {
    if text.parse::<SocketAddr>().is_ok_and(|a| a.port() != 0) {
        return true;
    }
    let Some((host, port)) = text.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        && port.parse::<u16>().is_ok_and(|port| port != 0)
}

impl FromStr for Address {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self> {
        let mut address = Self::default();
        let separator = |c: char| c.is_whitespace() || c == ',';
        for part in text.split(separator).filter(|part| !part.is_empty()) {
            if let Some(relay) = part.strip_prefix(RELAY) {
                address.relay = Some(relay.parse()?);
            } else if is_place(part) && address.places.len() < PLACES {
                address.places.push(part.to_owned());
            } else {
                return Err(invalid());
            }
        }
        if address.places.is_empty() && address.relay.is_none() {
            return Err(invalid());
        }
        Ok(address)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.places.join(" "))?;
        if let Some(relay) = &self.relay {
            let space = if self.places.is_empty() { "" } else { " " };
            write!(f, "{space}{RELAY}{relay}")?;
        }
        Ok(())
    }
}

impl Address {
    /// Names are looked up with the resolver of the system.
    pub(crate) async fn resolve(&self, id: EndpointId) -> Result<EndpointAddr> {
        let mut found = EndpointAddr::new(id);
        for place in &self.places {
            if let Ok(addresses) = tokio::net::lookup_host(place).await {
                found = found.with_addrs(addresses.take(PLACES).map(TransportAddr::Ip));
            }
        }
        if let Some(Relay(url)) = &self.relay {
            found = found.with_relay_url(url.clone());
        }
        if found.is_empty() {
            return Err(Error::new(
                ErrorCode::Unreachable,
                "The address of the other device is not known.",
            ));
        }
        Ok(found)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_one_screen_shows_the_other_accepts() {
        let text =
            "192.168.0.10:41000 [fd00::1]:41000 desk.lan:41000 relay=https://relay.example.com";
        let address: Address = text.parse().unwrap();
        assert_eq!(address.places.len(), 3);
        assert_eq!(address.to_string(), text);
        assert_eq!(
            "10.0.0.1:1, 10.0.0.2:2"
                .parse::<Address>()
                .unwrap()
                .places
                .len(),
            2
        );
        assert!("relay=https://relay.example.com".parse::<Address>().is_ok());
    }

    #[test]
    fn refuses_what_cannot_be_dialled() {
        for text in [
            "",
            "192.168.0.10",
            "192.168.0.10:0",
            "host:port",
            ":41000",
            "https://example.com",
            "a;b:22",
            "10.0.0.1:1 relay=http://relay.example.com",
            "relay=nothing",
        ] {
            assert!(text.parse::<Address>().is_err(), "{text}");
        }
        assert!("10.0.0.1:1 ".repeat(PLACES + 1).parse::<Address>().is_err());
    }
}
