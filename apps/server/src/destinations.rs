//! Where this server may open connections to (ADR-005).

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use enodia_core::{Error, ErrorCode, Result};
use tokio::net::TcpStream;

const TIMEOUT: Duration = Duration::from_secs(10);

/// Exact hosts and ports, checked again after name resolution.
#[derive(Debug, Clone, Default)]
pub struct Destinations {
    allowed: Vec<(String, u16)>,
    private: bool,
    /// Only tests can set this: no setting allows loopback.
    loopback: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Scope {
    Public,
    Private,
    Loopback,
    /// Link-local, metadata services, multicast, reserved and translation
    /// ranges that could hide any of those.
    Forbidden,
}

fn scope_v4(ip: Ipv4Addr) -> Scope {
    let [a, b, c, _] = ip.octets();
    match (a, b, c) {
        (127, ..) => Scope::Loopback,
        // Metadata and host services of Alibaba Cloud, Oracle and Azure.
        _ if [
            Ipv4Addr::new(100, 100, 100, 200),
            Ipv4Addr::new(192, 0, 0, 192),
            Ipv4Addr::new(168, 63, 129, 16),
        ]
        .contains(&ip) =>
        {
            Scope::Forbidden
        }
        (0, ..) | (169, 254, _) | (192, 0, 0) | (198, 18..=19, _) | (224.., ..) => Scope::Forbidden,
        (10, ..) | (172, 16..=31, _) | (192, 168, _) | (100, 64..=127, _) => Scope::Private,
        _ => Scope::Public,
    }
}

fn scope(ip: IpAddr) -> Scope {
    let ip = match ip {
        IpAddr::V4(ip) => return scope_v4(ip),
        IpAddr::V6(ip) => ip,
    };
    if let Some(v4) = ip.to_ipv4_mapped() {
        return scope_v4(v4);
    }
    let first = ip.segments()[0];
    if ip == Ipv6Addr::LOCALHOST {
        Scope::Loopback
    } else if ip == Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254) {
        Scope::Forbidden
    } else if first & 0xfe00 == 0xfc00 {
        Scope::Private
    } else if first & 0xe000 == 0x2000 && first != 0x2002 && ip.segments()[..2] != [0x2001, 0] {
        Scope::Public
    } else {
        Scope::Forbidden
    }
}

fn refused() -> Error {
    Error::new(
        ErrorCode::PermissionDenied,
        "This server is not allowed to connect to that host.",
    )
}

fn normalize(host: &str) -> String {
    host.trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

impl Destinations {
    /// `host:port` entries separated by commas. No patterns.
    pub fn parse(list: &str, private: bool) -> Result<Self> {
        let allowed = list
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .map(|entry| {
                entry
                    .rsplit_once(':')
                    .and_then(|(host, port)| Some((normalize(host), port.parse().ok()?)))
                    .filter(|(host, port)| {
                        *port != 0 && !host.is_empty() && !host.contains(['*', '/', ' '])
                    })
                    .ok_or_else(|| {
                        Error::invalid(format!("“{entry}” is not a host:port destination."))
                    })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            allowed,
            private,
            loopback: false,
        })
    }

    #[doc(hidden)]
    #[must_use]
    pub fn with_loopback_for_tests(mut self) -> Self {
        self.loopback = true;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.allowed.is_empty()
    }

    fn permits(&self, ip: IpAddr) -> bool {
        match scope(ip) {
            Scope::Public => true,
            Scope::Private => self.private,
            Scope::Loopback => self.loopback,
            Scope::Forbidden => false,
        }
    }

    /// Resolves once, refuses the host if any address is not allowed, and
    /// connects to the checked addresses only. A second lookup could return
    /// something else.
    pub async fn connect(&self, host: &str, port: u16) -> Result<TcpStream> {
        let host = normalize(host);
        if !self.allowed.contains(&(host.clone(), port)) {
            return Err(refused());
        }
        let unreachable = || {
            Error::new(
                ErrorCode::Unreachable,
                "The server could not reach this host.",
            )
        };
        let work = async {
            let addresses: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
                .await
                .map_err(|_| unreachable())?
                .collect();
            if !addresses.iter().all(|a| self.permits(a.ip())) {
                return Err(refused());
            }
            let stream = TcpStream::connect(addresses.as_slice())
                .await
                .map_err(|_| unreachable())?;
            stream.set_nodelay(true).map_err(|_| unreachable())?;
            Ok(stream)
        };
        tokio::time::timeout(TIMEOUT, work)
            .await
            .unwrap_or_else(|_| {
                Err(Error::new(
                    ErrorCode::Timeout,
                    "The host did not answer in time.",
                ))
            })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn dangerous_addresses_are_never_public() {
        let cases = [
            ("127.0.0.1", Scope::Loopback),
            ("127.9.9.9", Scope::Loopback),
            ("::1", Scope::Loopback),
            ("::ffff:127.0.0.1", Scope::Loopback),
            ("0.0.0.0", Scope::Forbidden),
            ("::", Scope::Forbidden),
            ("169.254.169.254", Scope::Forbidden),
            ("::ffff:169.254.169.254", Scope::Forbidden),
            ("100.100.100.200", Scope::Forbidden),
            ("168.63.129.16", Scope::Forbidden),
            ("fd00:ec2::254", Scope::Forbidden),
            ("fe80::1", Scope::Forbidden),
            ("224.0.0.1", Scope::Forbidden),
            ("255.255.255.255", Scope::Forbidden),
            ("ff02::1", Scope::Forbidden),
            ("64:ff9b::7f00:1", Scope::Forbidden),
            ("2002:7f00:1::", Scope::Forbidden),
            ("2001:0:1::", Scope::Forbidden),
            ("::127.0.0.1", Scope::Forbidden),
            ("10.0.0.1", Scope::Private),
            ("172.31.0.1", Scope::Private),
            ("192.168.1.1", Scope::Private),
            ("100.64.0.1", Scope::Private),
            ("fd12::1", Scope::Private),
            ("172.32.0.1", Scope::Public),
            ("93.184.215.14", Scope::Public),
            ("2606:4700::1111", Scope::Public),
        ];
        for (ip, expected) in cases {
            assert_eq!(scope(ip.parse().unwrap()), expected, "{ip}");
        }
    }

    #[tokio::test]
    async fn only_listed_hosts_and_allowed_networks() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let list = format!("localhost:{port}, 127.0.0.1:{port}, 10.0.0.1:22");
        let rules = Destinations::parse(&list, false).unwrap();
        for (host, port) in [
            ("localhost", port),
            ("127.0.0.1", port),
            ("127.0.0.1", 22),
            ("10.0.0.1", 22),
            ("example.com", 22),
        ] {
            let error = rules.connect(host, port).await.unwrap_err();
            assert_eq!(error.code, ErrorCode::PermissionDenied, "{host}:{port}");
        }
        let rules = rules.with_loopback_for_tests();
        rules.connect("LOCALHOST.", port).await.unwrap();
        for bad in ["host", "*:22", "a:0", ":22", "a:99999"] {
            assert!(Destinations::parse(bad, false).is_err(), "{bad}");
        }
    }
}
