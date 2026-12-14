use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use enodia_core::{Error, ErrorCode, Result};
use iroh::{
    Endpoint, RelayMap, RelayMode, SecretKey,
    dns::{DnsResolver, FallbackMode},
    endpoint::{BindOpts, Connection, PortmapperConfig, QuicTransportConfig, presets},
    tls::CaTlsConfig,
};

use crate::{Address, Relay, address::PLACES};

/// Long enough for a relay or a slow link, short enough to tell the user.
const DIAL: Duration = Duration::from_secs(10);
const STREAMS: u32 = 8;

/// Binds to `port`, or to any free one if it is zero. A port that was just
/// released may need a moment.
pub(crate) async fn bind(
    key: &[u8; 32],
    port: u16,
    relay: Option<&Relay>,
    alpn: &[u8],
) -> Result<Endpoint> {
    let mut attempt = 0;
    loop {
        match bind_once(key, port, relay, alpn).await {
            Err(_) if port != 0 && attempt < 20 => attempt += 1,
            result => return result,
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn bind_once(
    key: &[u8; 32],
    port: u16,
    relay: Option<&Relay>,
    alpn: &[u8],
) -> Result<Endpoint> {
    let failed = |error: iroh::endpoint::BindError| {
        tracing::debug!(%error, "the endpoint did not open");
        Error::new(
            ErrorCode::Unreachable,
            "Could not open a network port for direct sync.",
        )
    };
    // The same port for both families, so that one firewall rule is enough.
    let port = if port == 0 { free_port()? } else { port };
    let dns = DnsResolver::builder()
        .with_system_defaults()
        .with_fallback_mode(FallbackMode::Never)
        .build();
    let transport = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(STREAMS.into())
        .max_concurrent_uni_streams(0_u32.into())
        .keep_alive_interval(Duration::from_secs(10))
        .build();
    // Only a relay uses certificates. Without one this setting has no use, but
    // the one of the system would fail where no certificate store exists.
    let (relay, authorities) = match relay {
        Some(Relay(url)) => (
            RelayMode::Custom(RelayMap::from(url.clone())),
            CaTlsConfig::system(),
        ),
        None => (RelayMode::Disabled, CaTlsConfig::embedded()),
    };
    Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(key))
        .alpns(vec![alpn.to_vec()])
        .relay_mode(relay)
        .ca_tls_config(authorities)
        .portmapper_config(PortmapperConfig::Disabled)
        .dns_resolver(dns)
        .transport_config(transport)
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::UNSPECIFIED, port))
        .and_then(|builder| {
            builder.bind_addr_with_opts(
                (Ipv6Addr::UNSPECIFIED, port),
                BindOpts::default().set_is_required(false),
            )
        })
        .map_err(|_| Error::internal("Invalid port."))?
        .bind()
        .await
        .map_err(failed)
}

fn free_port() -> Result<u16> {
    std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| socket.local_addr())
        .map(|address| address.port())
        .map_err(|_| Error::new(ErrorCode::Unreachable, "No free network port."))
}

pub(crate) fn port(endpoint: &Endpoint) -> u16 {
    endpoint
        .bound_sockets()
        .iter()
        .find(|address| address.is_ipv4())
        .map_or(0, SocketAddr::port)
}

fn is_useful(address: &SocketAddr) -> bool {
    match address {
        SocketAddr::V4(v4) => !v4.ip().is_loopback() && !v4.ip().is_link_local(),
        // `fe80::/10` needs an interface name that the other side lacks.
        SocketAddr::V6(v6) => !v6.ip().is_loopback() && !v6.ip().is_unicast_link_local(),
    }
}

/// The address this computer uses for the rest of the world. Connecting a UDP
/// socket only asks for the route; nothing is sent to this documentation
/// address.
fn main_address() -> Option<IpAddr> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Where this device can be reached, as far as it can tell. The likeliest
/// comes first, for who types only one.
pub(crate) fn places(endpoint: &Endpoint) -> Vec<SocketAddr> {
    let all: Vec<_> = endpoint.addr().ip_addrs().copied().collect();
    let useful: Vec<_> = all.iter().copied().filter(is_useful).collect();
    let mut places = if useful.is_empty() { all } else { useful };
    let main = main_address();
    places.sort_by_key(|address| (Some(address.ip()) != main, address.is_ipv6()));
    places.truncate(PLACES);
    places
}

pub(crate) fn unreachable() -> Error {
    Error::new(ErrorCode::Unreachable, "Peer unreachable.")
}

pub(crate) async fn dial(
    endpoint: &Endpoint,
    key: &[u8; 32],
    address: &Address,
    alpn: &[u8],
) -> Result<Connection> {
    let id = iroh::EndpointId::from_bytes(key)
        .map_err(|_| Error::invalid("The key of this device is not valid."))?;
    let work = async {
        let address = address.resolve(id).await?;
        endpoint
            .connect(address, alpn)
            .await
            .map_err(|_| unreachable())
    };
    tokio::time::timeout(DIAL, work)
        .await
        .unwrap_or_else(|_| Err(unreachable()))
}
