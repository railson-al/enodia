# Security

Enodia has not had an independent security review yet. Until it does, treat releases as
previews, above all sync, pairing and the server. The design is in
[docs/threat-model.md](docs/threat-model.md) and [docs/adr](docs/adr).

## Report a vulnerability

Please do not open a public issue. Use **Security → Report a vulnerability** in the GitHub
repository. Say what you did, what happened and which version you used. Use made-up hosts
and credentials, never real ones.

## Supported versions

Only the latest release gets fixes.

## In scope

- Reading secrets from a locked vault, a backup, the sync server or a relay.
- Connecting without the host key check, or accepting a changed key without the user.
- Joining a device group, or staying in it after revocation.
- Reaching destinations the relay or managed sessions should refuse.
- Running code or reading local files through terminal output, SFTP or an imported file.

Malware that runs as you on an unlocked computer is out of scope. So is the content of
managed sessions on a server you chose to trust: the server can read them by design.
