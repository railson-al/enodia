# Threat model

| Asset | Threat | Control | Residual risk |
|---|---|---|---|
| Credentials at rest | Stolen disk or backup | Vault, ADR-003 | Weak master password |
| Credentials in use | Leak through UI, logs, errors | Summaries without secrets over IPC, redacted `Debug`, fixed error messages, no terminal data in logs | Malware on an unlocked device |
| SSH trust | Impersonated host | Fingerprint check before auth, change blocks | User accepts a false first fingerprint |
| Terminal | Hostile output (OSC, links, HTML) | xterm parser only, OSC 52 and links ignored, strict CSP | xterm or WebView bugs |
| Pasted commands | Hidden newline or control characters | Multiline paste confirmation, bracketed paste | User confirms anyway |
| SFTP | Remote path traversal, symlinks, partial files | Destination chosen by the user, names validated, no link following on recursive delete, temporary file then rename | Server lies about content |
| OpenSSH import | Command execution, huge Include trees | Nothing is executed, bounded depth, count and size, Include needs consent | |
| Sync server | Reads, forges, replays, withholds | E2EE, signatures, version vectors | Withholding and rollback for new devices, metadata |
| Pairing | Intercepted or guessed code | 128-bit single-use PSK, Noise, short code, approval | User approves the wrong device |
| Direct sync | Stranger on the network, revoked device, flooding | Device key proven by TLS, membership checked per request, bounded messages and handshakes, off by default | The open port reveals that a device listens; packet floods |
| Iroh relay | Operator observes or drops traffic | Only if the user names one, TLS verified, traffic encrypted end to end | Operator sees which devices talk and when |
| Monitoring | Hostile command output | Fixed command without input, 64 KiB limit, typed parser, unknown is never zero | Host lies about its metrics |
| SSH relay | Open proxy, SSRF, rebinding | Allowlist, resolved address checks, quotas | Destination sees the server address |
| Managed session | Compromised server | Off by default, explicit confirmation | Full access to that session |
| Dependencies | Known flaw or hostile update | Lock files, `cargo deny` and `pnpm audit`, few sources allowed, SBOM | Flaws nobody has reported yet |
| Downloads | Replaced installer | Checksums | No signatures yet, see [releasing](releasing.md) |

## Review status

No independent review has taken place. It is required before a public release, above all for
key derivation and wrapping ([ADR-003](adr/003-vault.md)), envelopes, revocation and key
rotation ([ADR-004](adr/004-sync.md)), the relay ([ADR-005](adr/005-relay-and-managed-sessions.md))
and pairing ([ADR-006](adr/006-p2p.md)).

`cargo audit` reports, on 2026-12-14:

- RUSTSEC-2026-0620 in `curve25519-dalek` 4.1.3, through `crypto_box`. Only the AVX-512 backend
  is wrong, and that version compiles it on nightly Rust alone. Accepted in `deny.toml` while
  `crypto_box` has no stable version without it. Do not build releases with nightly.
- `chrono`, `zvariant`, `zvariant_derive` and `zbus_names` as unmaintained. They come through Iroh and
  the Linux key store library. No flaw is reported in them.

## Recovery and test plan

Every parser of outside data is also fed thousands of damaged inputs (`robustness.rs`), from a
fixed seed. This is not coverage-guided fuzzing.

Negative tests required per phase: wrong password, tampered ciphertext, record moved
between rows, changed host key, forged and replayed envelopes, revoked device, refused
relay destinations, expired and reused pairing codes, oversized payloads, malformed
OpenSSH files, and restoring a backup into a clean profile.
