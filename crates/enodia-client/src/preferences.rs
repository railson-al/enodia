use std::collections::BTreeMap;

use enodia_core::{Error, Result};
use enodia_session::ReconnectPolicy;
use enodia_storage::Store;
use serde::{Deserialize, Serialize};

use crate::Client;

const SETTING: &str = "preferences";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Dark,
    Light,
    #[default]
    System,
}

/// Local, non-sensitive settings. Stored in clear so they apply before the
/// vault is unlocked; never put hosts or secrets here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    /// `auto` follows the interface theme.
    pub terminal_theme: String,
    pub terminal_font: String,
    pub terminal_font_size: u8,
    pub terminal_scrollback: u32,
    /// Empty uses the system default shell.
    pub shell: String,
    pub confirm_multiline_paste: bool,
    /// Zero disables automatic reconnection.
    pub reconnect_attempts: u32,
    /// Zero never locks automatically.
    pub vault_timeout_minutes: u32,
    pub close_sessions_on_lock: bool,
    pub monitor_interval_seconds: u32,
    /// Action name to shortcut, only for remapped actions.
    pub keybindings: BTreeMap<String, String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            terminal_theme: "auto".into(),
            terminal_font: "JetBrains Mono".into(),
            terminal_font_size: 13,
            terminal_scrollback: 5000,
            shell: String::new(),
            confirm_multiline_paste: true,
            reconnect_attempts: 5,
            vault_timeout_minutes: 15,
            close_sessions_on_lock: false,
            monitor_interval_seconds: 5,
            keybindings: BTreeMap::new(),
        }
    }
}

impl Preferences {
    fn validate(&self) -> Result<()> {
        let ok = (10..=24).contains(&self.terminal_font_size)
            && (100..=100_000).contains(&self.terminal_scrollback)
            && self.reconnect_attempts <= 20
            && self.vault_timeout_minutes <= 24 * 60
            && (2..=300).contains(&self.monitor_interval_seconds)
            && self.terminal_font.len() <= 200
            && self.shell.len() <= 4096
            && self.keybindings.len() <= 100;
        if ok {
            Ok(())
        } else {
            Err(Error::invalid("A preference is out of range."))
        }
    }
}

pub(crate) async fn load(store: &Store) -> Result<Preferences> {
    // Unreadable preferences fall back to defaults; they must not stop the app.
    Ok(store
        .setting(SETTING)
        .await?
        .and_then(|bytes| serde_json::from_slice::<Preferences>(&bytes).ok())
        .filter(|p| p.validate().is_ok())
        .unwrap_or_default())
}

impl Client {
    pub fn preferences(&self) -> Preferences {
        self.inner.preferences.borrow().clone()
    }

    pub async fn set_preferences(&self, preferences: Preferences) -> Result<()> {
        preferences.validate()?;
        let bytes = serde_json::to_vec(&preferences)
            .map_err(|_| Error::internal("Could not encode preferences."))?;
        self.inner.store.set_setting(SETTING, &bytes).await?;
        self.inner.preferences.send_replace(preferences);
        Ok(())
    }

    pub(crate) fn reconnect_policy(&self) -> ReconnectPolicy {
        ReconnectPolicy {
            max_attempts: self.preferences().reconnect_attempts,
            ..ReconnectPolicy::default()
        }
    }
}
