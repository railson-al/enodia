# Enodia

A desktop SSH client built with Rust. Terminals, files and snippets, with your hosts and keys
in an encrypted vault. It needs no account and no server, and it has no telemetry.

![Hosts by group, with their environment, key and last connection](docs/images/hosts.png)

| Terminals, dark theme | Files, light theme |
|---|---|
| ![Two SSH sessions side by side, next to the list of hosts](docs/images/terminals.png) | ![A folder of a host over SFTP](docs/images/files.png) |

The screenshots use example data.

> **Preview.** An early version for Linux and Windows. Published installers are in
> [Releases](https://github.com/railson-al/enodia/releases). See [known limits](#known-limits).

## What it does

- SSH with passwords or keys, and local terminals, in tabs and split panes.
- Shows the host's fingerprint before it sends any login, and stops if the key changes.
- File browser over SFTP, snippets, a command palette and import from `~/.ssh/config`.
- tmux sessions that keep running on the host.
- CPU, memory and disk of Linux hosts, with nothing installed on them.
- Optional sync between your computers: [directly](docs/direct-sync.md) or through
  [your own server](docs/self-hosting.md). Both carry only encrypted changes.

## Build it

You need Rust 1.95 or later, Node 24 and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
corepack enable
pnpm install
pnpm --dir apps/desktop tauri build
```

The installers are in `target/release/bundle`. Then read the [user guide](docs/user-guide.md).

## Known limits

- Tested mostly on Linux. The Windows installer has been tried by hand, without automated tests
  of the window or the local terminal. The macOS build has not been tried.
- Nothing is signed, so Windows SmartScreen may warn about an unknown publisher.
- It uses about 225 MB of memory when idle on Linux: see the [benchmarks](docs/benchmarks/README.md).
- No port forwarding, jump hosts, SSH agent or transfer of whole folders.
- Monitoring works with Linux hosts only.
- Managed sessions are readable by the server that runs them. They are off by default.
- If the app is killed during an upload, a `.enodia-*.part` file can stay on the host.

[What was tested and how](docs/traceability.md) lists every requirement.

## More

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Threat model](docs/threat-model.md) ·
[Decisions](docs/adr) · [Changes](CHANGELOG.md)

Licensed under [AGPL-3.0](LICENSE).
