# ADR-008: WebView hardening

Status: accepted.

- The CSP only allows bundled scripts, styles and fonts. No remote origin is reachable from the WebView.
- The WebView has event and window permissions only. File dialogs and disk access run in Rust.
- Tauri's optional `freezePrototype` stays off. xterm 6 assigns `toString` on plain objects, which
  throws when `Object.prototype` is frozen and leaves a blank window. The option limits prototype
  pollution after script injection, which the CSP already has to prevent. Revisit when xterm changes.
- Inline styles are allowed because xterm and React set element styles.
- The WebView has no clipboard read permission. The terminal's *Paste* action calls the Rust command
  `clipboard_read`, which returns plain text of at most 4 MiB. The text then takes the same path as
  a keyboard paste: multi-line confirmation and removal of control characters. Script injected into
  the WebView could call it too, but that script could already type into open sessions. `arboard`
  (MIT or Apache-2.0) does the reading, without its image support.
- The page draws the title bar, so the WebView may also move, minimize, maximize and close its own
  window. It cannot open, resize or reposition windows.
