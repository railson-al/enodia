# Changes

Versions follow [SemVer](https://semver.org). Before 1.0 a minor version may change the sync
protocol; the notes say so.

## Unreleased

- New design with its own screens for hosts, terminal, files, monitor, keys, snippets and sync.
  The status bar is gone: the navigation shows open sessions and sync problems.
- Hosts can be marked as staging or production. Snippets always ask before they run in production.
- Connect by typing `user@address`, without saving the host.
- Test a connection from the host form.
- The host list shows when this computer last connected.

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
