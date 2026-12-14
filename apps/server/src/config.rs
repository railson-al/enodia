use std::{net::SocketAddr, path::PathBuf, time::Duration};

use enodia_core::{Error, Result};
use enodia_protocol::api::audience;

use crate::destinations::Destinations;

pub struct Config {
    pub listen: SocketAddr,
    pub data: PathBuf,
    /// Host and port devices connect to. Login answers are bound to it.
    pub audience: String,
    /// Take the client address from the last `X-Forwarded-For` entry.
    pub behind_proxy: bool,
    pub storage_quota: u64,
    pub relay: bool,
    pub managed_sessions: bool,
    pub destinations: Destinations,
    /// How long a managed session lives without anyone attached.
    pub session_ttl: Duration,
}

const MAX_TTL_HOURS: u64 = 24 * 7;

impl Config {
    /// Reads `ENODIA_*` settings. Unknown or malformed values stop the start.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let text = |name: &str, default: &str| get(name).unwrap_or_else(|| default.to_owned());
        let flag = |name: &str| match text(name, "false").as_str() {
            "true" => Ok(true),
            "false" | "" => Ok(false),
            _ => Err(Error::invalid(format!("{name} must be true or false."))),
        };
        let number = |name: &str, default: &str| {
            text(name, default)
                .parse::<u64>()
                .map_err(|_| Error::invalid(format!("{name} must be a number.")))
        };
        let hours = number("ENODIA_SESSION_TTL_HOURS", "24")?;
        if !(1..=MAX_TTL_HOURS).contains(&hours) {
            return Err(Error::invalid(format!(
                "ENODIA_SESSION_TTL_HOURS must be between 1 and {MAX_TTL_HOURS}."
            )));
        }
        let config = Self {
            listen: text("ENODIA_LISTEN", "127.0.0.1:8470")
                .parse()
                .map_err(|_| Error::invalid("ENODIA_LISTEN must be an address and port."))?,
            data: text("ENODIA_DATA", "data").into(),
            audience: audience(&text("ENODIA_PUBLIC_URL", "http://127.0.0.1:8470"))?,
            behind_proxy: flag("ENODIA_BEHIND_PROXY")?,
            storage_quota: number("ENODIA_STORAGE_MB", "512")?.saturating_mul(1024 * 1024),
            relay: flag("ENODIA_RELAY")?,
            managed_sessions: flag("ENODIA_MANAGED_SESSIONS")?,
            destinations: Destinations::parse(
                &text("ENODIA_DESTINATIONS", ""),
                flag("ENODIA_PRIVATE_DESTINATIONS")?,
            )?,
            session_ttl: Duration::from_secs(hours * 3600),
        };
        if (config.relay || config.managed_sessions) && config.destinations.is_empty() {
            return Err(Error::invalid(
                "List the allowed hosts in ENODIA_DESTINATIONS to use the relay or managed sessions.",
            ));
        }
        Ok(config)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn load(values: &[(&str, &str)]) -> Result<Config> {
        Config::from_env(|name| {
            values
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
        })
    }

    #[test]
    fn safe_defaults_and_strict_values() {
        let config = load(&[]).unwrap();
        assert!(config.listen.ip().is_loopback());
        assert!(!config.relay && !config.managed_sessions && !config.behind_proxy);

        let config = load(&[("ENODIA_PUBLIC_URL", "https://Sync.Example.com:443/")]).unwrap();
        assert_eq!(config.audience, "sync.example.com");
        for url in [
            "http://sync.example.com",
            "sync.example.com",
            "https://",
            "https://a/b",
        ] {
            assert!(load(&[("ENODIA_PUBLIC_URL", url)]).is_err(), "{url}");
        }
        assert!(load(&[("ENODIA_RELAY", "yes")]).is_err());
        assert!(load(&[("ENODIA_RELAY", "true")]).is_err());
        assert!(load(&[("ENODIA_SESSION_TTL_HOURS", "9999")]).is_err());
        let relay = load(&[
            ("ENODIA_RELAY", "true"),
            ("ENODIA_DESTINATIONS", "db.example.com:22"),
        ]);
        assert!(relay.unwrap().relay);
    }
}
