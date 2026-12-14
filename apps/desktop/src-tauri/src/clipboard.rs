//! Clipboard text for the terminal's Paste action. The WebView has no clipboard
//! read permission, so this is the only way in, and it only returns text.

use enodia_core::{Error, Result};

/// Far above any sensible paste, and keeps the IPC reply bounded.
const MAX_TEXT: usize = 4 * 1024 * 1024;

/// An empty string means there is no text to paste.
#[tauri::command]
pub async fn clipboard_read() -> Result<String> {
    tokio::task::spawn_blocking(read)
        .await
        .map_err(|_| unavailable())?
}

fn read() -> Result<String> {
    let text = match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
        Ok(text) => text,
        Err(arboard::Error::ContentNotAvailable) => String::new(),
        // The cause is dropped: it could quote what was copied.
        Err(_) => return Err(unavailable()),
    };
    check(text)
}

fn check(text: String) -> Result<String> {
    if text.len() > MAX_TEXT {
        return Err(Error::invalid("The copied text is too large to paste."));
    }
    Ok(text)
}

fn unavailable() -> Error {
    Error::internal("The clipboard could not be read. Use the paste shortcut instead.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_text_is_refused() {
        assert!(check("a".repeat(MAX_TEXT)).is_ok());
        assert!(check("a".repeat(MAX_TEXT + 1)).is_err());
    }
}
