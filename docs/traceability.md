# Requirements and evidence

State of 2026-12-14, checked on Ubuntu 26.04. The redesign of ADR-010 changed the native tests; they
have not run again since. "Native" means the real application driven
through WebDriver (`tests/native`). "OpenSSH" means tests against a disposable OpenSSH server.

| Requirement | Evidence | Not shown |
|---|---|---|
| FR-01 Hosts | Core tests, `App.test.tsx`, `hosts.test.tsx`, native 02 | |
| FR-02 Groups and tags | Core tests, `tree.test.ts` | |
| FR-03 SSH | OpenSSH: password, keys, resize, Unicode, interrupt, changed host key; native 02 | Servers other than OpenSSH |
| FR-04 Tabs | `workspace.test.ts`, native 02 | |
| FR-05 Split view | `workspace.test.ts`, native 02 | |
| FR-06 Local terminal | `enodia-terminal` and profile tests, native 02 | ConPTY, macOS |
| FR-07 Keys | OpenSSH: generated key; vault and core tests | |
| FR-08 SFTP | OpenSSH: round trip, overwrite, cancel, failure isolation; native 03 | Whole folders are not supported |
| FR-09 Snippets | `productivity.test.tsx`, `snippets.test.tsx`, native 03 | |
| FR-10 OpenSSH import | `productivity.rs`, damaged files in `robustness.rs` | |
| FR-11 Monitoring | OpenSSH: metrics on the open connection; parser tests; native 05 | Non-Linux hosts are reported as unavailable |
| FR-12 Persistence | OpenSSH: tmux; `server.rs`: managed sessions move and expire; native 03 for tmux | Managed sessions through the native UI |
| FR-13 Self-hosted sync | `server.rs`, `enodia-sync` tests, native 04 | Clean VPS with a real domain |
| FR-14 Gateway | `server.rs`: only allowed hosts, fingerprint checked by the client | Relay through the native UI |
| FR-15 Direct sync | `peers.rs` in two crates, native 05, `scripts/p2p-networks.sh`: container networks with and without a route and with a self-hosted relay | Two physical machines, real NAT |
| FR-16 Vault and recovery | `enodia-vault` tests, backup into a clean profile, native 02 | OS key stores with a real session |
| FR-17 Preferences | `profile.rs`, native 02 | |
| FR-18 Command palette | `productivity.test.tsx`, `keybindings.test.ts`, native 03 | |
| NFR-01 No plain secrets | Tests search the database and server files for known secrets | |
| NFR-02 Independence | No default server, relay, DNS fallback or telemetry | |
| NFR-03 Startup and memory | [Benchmarks](benchmarks/README.md): met on Linux, with the memory goal changed from 150 to 250 MB | macOS, Windows |
| NFR-04 Latency, 20 sessions | [Benchmarks](benchmarks/README.md) | Real display, macOS, Windows |
| NFR-05 Distribution | Linux deb, rpm and AppImage built; native 02 with the unpacked AppImage; Windows msi and setup.exe built in CI and tried by hand; macOS dmg built in CI; checksums and SBOM scripted | macOS in use, signatures, clean machines |
| NFR-06 Accessibility | Keyboard tests, `eslint-plugin-jsx-a11y` | Test with a screen reader |
| NFR-07 Migrations | Upgrade from every older schema, copy before upgrade | An upgrade between released versions |
| NFR-08 Limits | Bounded queues, sizes and times, with tests for oversized input and cancelled work | Long soak test |
