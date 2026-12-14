# ADR-002: SSH, PTY and terminal IPC

Status: accepted for Linux, pending on macOS/Windows · 2026-12-14

- **SSH** uses russh with modern algorithms only. SHA-1 RSA signatures are removed
  from the offered list. `check_server_key` accepts only an already trusted key,
  so an unknown or changed key ends the connection before authentication. The UI
  asks the user and then opens a *new* connection.
- **PTY** uses portable-pty with one dedicated reader thread and one writer thread
  per session, because its I/O blocks.
- **Transport contract**: two bounded channels (`TerminalTransport`). SSH, local
  PTY and managed sessions implement the same contract.
- **Output**: the session supervisor keeps a 2 MiB ring addressed by an absolute
  byte cursor. The UI reads frames over a Tauri channel as raw bytes
  (`cursor: u64 LE | gap: u8 | data`) and acknowledges what xterm has parsed. When
  the controlling view falls 1 MiB behind, the supervisor stops reading from the
  transport, which pushes back on the SSH window or PTY.
- A replay that starts after the requested cursor sets `gap`. The UI says that
  output is missing and never simulates it.
