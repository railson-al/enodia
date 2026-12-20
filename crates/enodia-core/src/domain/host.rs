use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Error, Result};

const MAX_NAME: usize = 200;
const MAX_NOTES: usize = 20_000;
const MAX_TAGS: usize = 50;

/// How a session to this host is carried. See ADR-005 for trust boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    /// SSH straight from this device.
    #[default]
    Direct,
    /// Direct SSH, attached to a tmux session on the host.
    Tmux,
    /// SSH tunnelled through the user's server, still end to end.
    Relay,
    /// SSH terminated by the user's server, which must be trusted.
    Managed,
}

/// What the host is used for. Saved commands ask before running in production.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    #[default]
    None,
    Staging,
    Production,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub id: Uuid,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub identity_id: Option<Uuid>,
    pub group_id: Option<Uuid>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub sort_order: i64,
    #[serde(default)]
    pub session_mode: SessionMode,
    #[serde(default)]
    pub environment: Environment,
    /// Names from the app's icon and color sets. An app that does not know a
    /// name shows the default, so a newer device can add more.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

/// Unvalidated input for creating or updating a host.
#[derive(Debug, Clone, Deserialize)]
pub struct HostDraft {
    pub id: Option<Uuid>,
    #[serde(default)]
    pub name: String,
    pub address: String,
    pub port: u16,
    pub username: String,
    pub identity_id: Option<Uuid>,
    pub group_id: Option<Uuid>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub session_mode: SessionMode,
    #[serde(default)]
    pub environment: Environment,
    /// Names from the app's icon and color sets. An app that does not know a
    /// name shows the default, so a newer device can add more.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
}

impl HostDraft {
    pub fn validate(self, sort_order: i64) -> Result<Host> {
        let address = validate_address(&self.address)?;
        if self.port == 0 {
            return Err(Error::invalid("Port must be between 1 and 65535."));
        }
        let username = self.username.trim().to_owned();
        if username.is_empty() || username.len() > MAX_NAME || has_control(&username) {
            return Err(Error::invalid("Enter a valid username."));
        }
        let name = self.name.trim();
        let name = if name.is_empty() { &address } else { name }.to_owned();
        if name.len() > MAX_NAME || has_control(&name) {
            return Err(Error::invalid("Host name is too long or invalid."));
        }
        if self.notes.len() > MAX_NOTES {
            return Err(Error::invalid("Notes are too long."));
        }
        Ok(Host {
            id: self.id.unwrap_or_else(Uuid::new_v4),
            name,
            address,
            port: self.port,
            username,
            identity_id: self.identity_id,
            group_id: self.group_id,
            tags: normalize_tags(self.tags)?,
            notes: self.notes,
            sort_order,
            session_mode: self.session_mode,
            environment: self.environment,
            icon: validate_symbol(self.icon)?,
            color: validate_symbol(self.color)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: Uuid,
    pub name: String,
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub sort_order: i64,
}

impl Group {
    pub fn validate(&self) -> Result<()> {
        let name = self.name.trim();
        if name.is_empty() || name.len() > MAX_NAME || has_control(name) {
            return Err(Error::invalid("Enter a valid group name."));
        }
        Ok(())
    }
}

fn has_control(value: &str) -> bool {
    value.chars().any(char::is_control)
}

/// Accepts DNS names, IPv4 and IPv6 (optionally bracketed). Rejects anything
/// that could be confused with a URL, an option or a user@host form.
pub fn validate_address(value: &str) -> Result<String> {
    let value = value.trim();
    let inner = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value);
    let without_zone = inner.split('%').next().unwrap_or(inner);
    if without_zone.parse::<std::net::IpAddr>().is_ok() {
        return Ok(inner.to_owned());
    }
    let valid = !inner.is_empty()
        && inner.len() <= 253
        && inner.trim_end_matches('.').split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        });
    if valid {
        Ok(inner.to_owned())
    } else {
        Err(Error::invalid("Enter a valid host name or IP address."))
    }
}

/// A short lowercase name such as `hard-drive`; empty means the default.
fn validate_symbol(name: Option<String>) -> Result<Option<String>> {
    let Some(name) = name.filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    let valid = name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if valid {
        Ok(Some(name))
    } else {
        Err(Error::invalid("Choose a valid icon and color."))
    }
}

/// Trims, drops blanks and de-duplicates case-insensitively, keeping order.
pub fn normalize_tags(tags: Vec<String>) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim();
        if tag.is_empty() || out.iter().any(|t| t.to_lowercase() == tag.to_lowercase()) {
            continue;
        }
        if tag.len() > 60 || has_control(tag) {
            return Err(Error::invalid("Tags must be at most 60 characters."));
        }
        out.push(tag.to_owned());
    }
    if out.len() > MAX_TAGS {
        return Err(Error::invalid("Too many tags."));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for ok in [
            "example.com",
            "10.0.0.1",
            "::1",
            "[fe80::1]",
            "fe80::1%eth0",
            "db_1",
            "localhost",
        ] {
            assert!(validate_address(ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            " ",
            "a b",
            "user@host",
            "ssh://x",
            "-oProxyCommand=x",
            "a..b",
            "host:22",
            "x;rm",
        ] {
            assert!(validate_address(bad).is_err(), "{bad}");
        }
        assert_eq!(validate_address("[::1]").unwrap(), "::1");
    }

    #[test]
    fn symbols_are_short_names() {
        let check = |name: &str| validate_symbol(Some(name.into()));
        assert_eq!(check("hard-drive").unwrap().as_deref(), Some("hard-drive"));
        assert_eq!(check("").unwrap(), None);
        for bad in ["Hard", "a b", "url(x)", "<svg>", &"a".repeat(33)] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn hosts_saved_by_older_versions_still_load() {
        let host: Host = serde_json::from_value(serde_json::json!({
            "id": Uuid::nil(), "name": "a", "address": "a", "port": 22, "username": "u",
            "identity_id": null, "group_id": null,
        }))
        .unwrap();
        assert_eq!((host.icon, host.color), (None, None));
        assert_eq!(host.environment, Environment::None);
    }

    #[test]
    fn tags_are_normalized() {
        let tags = normalize_tags(vec![" Prod ".into(), "prod".into(), "".into(), "db".into()]);
        assert_eq!(tags.unwrap(), ["Prod", "db"]);
    }
}
