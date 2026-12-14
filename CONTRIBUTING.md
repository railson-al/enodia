# Contributing

Contribution terms (DCO or CLA) are not decided yet, see
[ADR-007](docs/adr/007-license.md). Please open an issue before a large change.

Read [.prd/AGENTS.md](.prd/AGENTS.md) first. It has the rules for the whole repository.
Accepted decisions are in [docs/adr](docs/adr).

## Set up

You need Rust 1.95 or later, Node 24 and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
corepack enable
pnpm install
pnpm --dir apps/desktop tauri dev
```

## Check a change

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm --dir apps/desktop lint
pnpm --dir apps/desktop build
pnpm --dir apps/desktop test
```

Tests against a real OpenSSH server need Docker. The server is disposable:

```sh
scripts/with-openssh.sh cargo test --workspace -- --include-ignored
```

The real application can be driven on Linux with `Xvfb` and `WebKitWebDriver`:

```sh
pnpm --dir apps/desktop build
cargo build -p enodia-server
cargo build -p enodia-desktop --features tauri/custom-protocol
scripts/with-openssh.sh python3 tests/native/phase02.py   # also phase03, 04 and 05
python3 tests/native/menus.py                              # menus, paste and drag; needs xdotool
```

Phase 03 needs a debug build: only there can a test answer the native file dialogs.

## Layout

| Path | Content |
|---|---|
| `crates/enodia-core` | Domain and use cases. No Tauri, Axum, SSH or SQL. |
| `crates/enodia-client` | Everything the desktop does, without a UI. |
| `crates/enodia-{vault,storage,sync,protocol,p2p}` | Encryption, database and sync. |
| `crates/enodia-{ssh,sftp,terminal,session,monitor}` | Connections and sessions. |
| `apps/desktop` | React UI and the thin Tauri layer. |
| `apps/server` | Optional server. |

Never edit a published migration. Changes to cryptography, pairing, revocation or recovery
need an ADR, a threat model update and a negative test.
