# ADR-005: Relay and managed sessions

Status: accepted direction · 2026-12-14

Three independent server features, each off unless enabled: sync (default on), relay,
managed sessions.

- **Relay** copies opaque bytes over an authenticated WebSocket. SSH, including host key
  verification, ends on the desktop. Destinations must be allowlisted as exact host and
  port. Names are resolved once, every resolved address is checked, and the connection
  uses the checked address, which defeats DNS rebinding. Loopback, link-local, metadata,
  multicast and unspecified addresses are always refused; private ranges need explicit
  server configuration.
- **Managed sessions** end SSH on the server. It sees the terminal and receives the
  credential over TLS, in memory only, for as long as the connection setup needs it.
  The client sends the trusted host key; the server refuses any other. One controller,
  others observe. A detached session ends after its TTL (24 h by default). A server
  restart ends sessions.
