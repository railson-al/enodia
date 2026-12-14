# Foundation spike report

Date: 2026-12-14. Host: Linux 7.0 x86_64, 12 threads, Rust 1.99.1, release build.
**Only Linux was exercised.** macOS and Windows are unverified.

| Area | Result | Evidence |
|---|---|---|
| Host key rejected before auth (russh 0.66.1) | Pass | Connection ends with `UnknownKey`; no auth call is possible |
| Password auth, wrong then right, same connection | Pass | `Failure`, then `Success` against OpenSSH 10.2 |
| Remote PTY, resize, ANSI, Unicode | Pass | `çé漢` with SGR intact |
| Remote output burst | 3.09 MB in 0.39 s | `seq 1 400000` through `docker exec` stdio bridge |
| SFTP subsystem (russh-sftp 4.0.0) | Pass | `realpath .` |
| Local PTY (portable-pty 0.9.0) | Pass | `24 80` → resize → `40 120`, UTF-8 input |
| OS key store (keyring 4.2.0, Secret Service) | Pass | Binary secret round trip, then delete |
| Iroh 1.7.0 without public infrastructure | Pass, loopback only | `presets::Minimal` + `RelayMode::Disabled`, 6 ms dial. No LAN/WAN test |
| SQLite (sqlx 0.9.1, bundled 3.54.1, WAL) | Pass | |
| Argon2id, t=3 p=4 | 19 MiB 60 ms, 64 MiB 200 ms, 128 MiB 410–460 ms | Informs ADR-003 |

## Version choices

- Tauri stays on 2.x; 3.0 is alpha.
- TypeScript 6.0, because typescript-eslint 8 does not support 7 yet.
- russh 0.66 pulls `ssh-key` 0.7 release candidates. Use `russh::keys` so there is one version.
- MSRV is declared as 1.95 but only 1.99.1 has been built.

## Docker fixture

`tests/fixtures/openssh` is the reference image. Some daemons cannot publish
ports; `ENODIA_FIXTURE_BRIDGE=1` makes `scripts/with-openssh.sh` use
`docker exec … sshd -i` instead.
