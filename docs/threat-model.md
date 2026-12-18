# Threat model

| Asset | Threat | Control | Residual risk |
|---|---|---|---|
| Credentials at rest | Stolen disk or backup | Vault, ADR-003 | Weak master password |
| Credentials in use | Leak through UI, logs, errors; walk-up access to an unlocked app | Summaries without secrets over IPC, redacted `Debug`, fixed error messages, no terminal data in logs. Key export, backup export and pairing a new device require the master password. The auto-lock counts only key presses, clicks, pastes and scrolling, not terminal replies to the remote host | Malware on an unlocked device. Vaults unlocked only by the OS key store have no password to ask |
| SSH trust | Impersonated host | Fingerprint check before auth, change blocks. Host-key prompts come from this device's handshake; errors written by the sync server cannot carry host keys or prompt codes. The exception is starting a managed session, where the server runs SSH: it can report a key only for the host being opened, and the app fills in the address and the key trusted before | User accepts a false first fingerprint |
| Terminal | Hostile output (OSC, links, HTML) | xterm parser only, OSC 52 and links ignored, strict CSP | xterm or WebView bugs |
| Pasted commands | Hidden newline or control characters | Multiline paste confirmation that shows the text as pasted and states how much lies beyond 5,000 characters, with a second confirmation before pasting text that was not shown; bracketed paste | User confirms anyway |
| SFTP | Remote path traversal, symlinks, partial files, huge listings | Destination chosen by the user, names validated, recursive delete checks before each removal that no parent became a link and has a 30-minute limit, listings capped while they are received, temporary file then rename | Server lies about content. A short race between the check and each removal, because SFTP has no handle-relative operations |
| OpenSSH import | Command execution, huge Include trees, costly patterns | Nothing is executed, bounded depth, count and size, Include needs consent, host patterns up to 255 bytes, bounded matching work | |
| Sync server | Reads, forges, replays, withholds; a revoked device keeps access; floods | E2EE, signatures, version vectors. Per-device accepted-sequence marks kept outside the log, epoch numbers bounded. The server does not relay envelopes of revoked authors and never compacts control envelopes. Devices revoke server registrations that are not group members after 30 minutes, push their Revoke before revoking at the server, and pace instant replies. Per-client and per-IPv6-/48 request slots and rate budgets, bodies read within 30 s before a shared slot is taken, sign-in challenges stored only for registered devices (at most 8 each) | Withholding and rollback for new devices, metadata. Inflated version entries for third devices (ADR-004 known limits). A device that a revoked device registered keeps server access until 30 minutes after a running device first sees it. A revoked device can revoke its revoker once (mutual revocation) |
| Pairing | Intercepted or guessed code, strangers blocking it | 128-bit single-use PSK, Noise, short code, approval, master password before an invite. Connections handled in parallel with address validation and per-address limits; a connection must send a complete first message, and failures from strangers do not end the pairing | User approves the wrong device. A flood can delay a pairing until the code expires |
| Direct sync | Stranger on the network, revoked device, flooding | Device key proven by TLS, membership checked per request, bounded messages; QUIC address validation, at most 4 pending handshakes per address (/64) and 32 in total, 5 s handshake timeout; off by default | The open port reveals that a device listens; packet floods. Connections through a relay share one handshake limit |
| Iroh relay | Operator observes or drops traffic | Only if the user names one, TLS verified, traffic encrypted end to end | Operator sees which devices talk and when |
| Monitoring | Hostile command output | Fixed command without input, 64 KiB limit, typed parser, unknown is never zero | Host lies about its metrics |
| SSH relay | Open proxy, SSRF, rebinding | Allowlist, resolved address checks, quotas | Destination sees the server address |
| Managed session | Compromised server | Off by default, explicit confirmation | Full access to that session |
| Dependencies | Known flaw or hostile update | Lock files, `cargo deny` and `pnpm audit`, few sources allowed, SBOM | Flaws nobody has reported yet |
| Downloads | Replaced installer | Checksums | No signatures yet, see [releasing](releasing.md) |

## Known advisories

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
