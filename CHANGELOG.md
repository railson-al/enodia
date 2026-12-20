# Changes

Versions follow [SemVer](https://semver.org). Before 1.0 a minor version may change the sync
protocol; the notes say so.

## Unreleased

## 0.2.0

- New design with its own screens for hosts, terminal, files, monitor, keys, snippets and sync.
  The status bar is gone: the navigation shows open sessions and sync problems.
- Hosts can be marked as staging or production. Snippets always ask before they run in production.
- Connect by typing `user@address`, without saving the host.
- Test a connection from the host form.
- The host list shows when this computer last connected.

Security, from an internal audit:

- A revoked device can no longer keep or regain access to sync, and the app revokes devices that
  are on the server but not in the group.
- Exporting a backup or pairing a device asks for the master password when the vault has one.
- Output from a remote host no longer postpones the automatic lock.
- Pasting several lines shows what the preview leaves out and asks again before pasting it.
- The sync server can no longer trigger prompts for a host key or password with its errors.
- Limits for large SFTP folders, OpenSSH configurations, pairing attempts and server requests.
  Recursive delete over SFTP stops if a folder is swapped for a link.

Upgrade:

- The database of the app does not change.
- The database of the server changes (migration 0002). Back it up first, see
  [self-hosting](docs/self-hosting.md#backup-restore-and-upgrade).
- The format of sync messages does not change, but the new revocation rules only protect devices
  that run 0.2.0. A device with 0.1.0 also clears the environment of a host it edits. Update every
  device and the server.

## 0.1.0

First version, a preview for Linux and Windows.

- SSH and local terminals with tabs, split panes and layouts that survive a restart.
- Encrypted vault, Ed25519 key generation, key import, encrypted backup.
- Hosts with nested groups and tags, import from OpenSSH configuration, drag and drop, and
  an icon or logo and a color for each host. Keys can be created from the host form.
- Right-click menus for hosts, files, identities, snippets, tabs and terminals.
- SFTP, snippets, command palette, custom shortcuts, light and dark themes.
- The title bar is part of the app and holds the tabs.
- tmux sessions.
- Optional server: encrypted sync, SSH relay and managed sessions.
- Direct sync between devices.
- Monitoring of Linux hosts.

Known limits are in the [README](README.md#known-limits).
