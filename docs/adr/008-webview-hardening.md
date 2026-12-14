# ADR-008: WebView hardening

Status: accepted.

- The CSP only allows bundled scripts, styles and fonts. No remote origin is reachable from the WebView.
- The WebView has event and window permissions only. File dialogs and disk access run in Rust.
- Tauri's optional `freezePrototype` stays off. xterm 6 assigns `toString` on plain objects, which
  throws when `Object.prototype` is frozen and leaves a blank window. The option limits prototype
  pollution after script injection, which the CSP already has to prevent. Revisit when xterm changes.
- Inline styles are allowed because xterm and React set element styles.
