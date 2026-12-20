# User guide

Enodia works without an account and without a server. Everything below runs on your computer.

## First start

Choose a master password, or let the key store of your system unlock Enodia if it has one.
The vault holds your hosts, keys, passwords and snippets. **If you lose every way to unlock it,
the data is gone.** Make a backup in **Settings → Backup**. It has its own passphrase.

## Hosts

- Add a host with name, address, port, user and login method. Passwords are optional:
  Enodia asks when it needs one.
- Under *Sign in with*, choose a password or an SSH key. *New key* creates or imports one without
  leaving the form; copy its public key there and add it to the host.
- *Environment* marks a host as staging or production. On a production host every snippet asks
  before it runs.
- *Test connection* signs in once with the form as it is and saves nothing. It never accepts an
  unknown fingerprint.
- To connect without saving, type `user@address` or `user@address:port` in the search box and press
  Enter. *Save host* above the terminal keeps it; otherwise it is forgotten when Enodia closes.
- Groups can contain groups. Deleting a group keeps its hosts.
- Drag a host to reorder it or to put it in a group. In the list next to the terminals, drop it
  below the last row to take it out of its group. Without a mouse, use *Move up*, *Move down* and the group field in *Edit*.
- Right-click a host or group for its actions. *Change icon…* gives a host its own icon
  or logo, such as Ubuntu or Docker, and color.
- Search looks at names, addresses and tags.
- **Import** reads an OpenSSH configuration. You see the hosts first and choose. Nothing in
  the file is run, and options that Enodia does not support are listed.

### The fingerprint question

The first time you connect, Enodia shows the fingerprint of the host. Compare it with one you
got another way, for example with `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` on the
host's console. If the key changes later, Enodia stops before it sends any login. This
happens after a reinstall, and also when someone pretends to be your host.

## Terminals

Tabs can be renamed, reordered and split. Enodia restores your layout after a restart, but as
disconnected panes: an SSH connection ends when the app closes. To keep work running:

- **tmux**: choose *Direct SSH with tmux* under *More options* of the host. tmux must be installed there.
- **Managed session**: needs [your own server](self-hosting.md), which can read that session.

Right-click a tab or a terminal for its actions. Programs that use the mouse, such as vim or htop,
get the right click themselves: hold Shift, or right-click the bar above the terminal.

Pasting several lines asks first.

| Action | Linux, Windows | macOS |
|---|---|---|
| Command palette | Ctrl+Shift+P, or Ctrl+K outside terminals | Cmd+Shift+P, Cmd+K |
| New local terminal | Ctrl+Shift+T | Cmd+Shift+T |
| Close pane or tab | Ctrl+Shift+W | Cmd+Shift+W |
| Next / previous tab | Ctrl+PageDown / PageUp | Cmd+PageDown / PageUp |
| Split right / down | Ctrl+Shift+\\ / Ctrl+Shift+- | Cmd+Shift+\\ / Cmd+Shift+- |
| Next / previous pane | Ctrl+Shift+→ / ← | Cmd+Shift+→ / ← |
| Copy selection | Ctrl+Shift+C | Cmd+C |
| Search hosts | Ctrl+Shift+F | Cmd+Shift+F |
| Host list next to the terminals | Ctrl+Shift+B | Cmd+Shift+B |
| Monitor panel | Ctrl+Shift+J | Cmd+Shift+J |
| Lock vault | Ctrl+Shift+L | Cmd+Shift+L |

Change them in **Settings**.

## Files, snippets, monitoring

- **Files** copies files in both directions. It never replaces an existing file without asking.
  Whole folders cannot be transferred yet.
- **Snippets** are inserted into the focused terminal. They run only when you say so, and a
  production host always asks first.
- **Monitor** and the panel below the terminals show CPU, memory, disk, load and uptime of a connected Linux host. Nothing is
  installed on it. Values that cannot be read are shown as unavailable.

## Several computers

Connect them [directly](direct-sync.md) or through [your own server](self-hosting.md). Both carry
only encrypted changes. If two computers change the same item while apart, Enodia keeps both
versions and asks you.

Revoke a lost computer in **Sync**. It gets nothing new, but keeps what it already had.
Replace the passwords and keys it knew.

## Upgrade, go back, remove

Install the new version over the old one. When the database format changes, Enodia first
copies the old one to `enodia.pre-migration.db` in the same folder:

| System | Folder |
|---|---|
| Linux | `~/.local/share/dev.enodia.desktop` |
| macOS | `~/Library/Application Support/dev.enodia.desktop` |
| Windows | `%APPDATA%\dev.enodia.desktop` |

To go back, close Enodia, install the old version, and replace `enodia.db` with that copy.
Remove `enodia.db-wal` and `enodia.db-shm` if they exist. Changes made after the upgrade are lost.

Removing the app leaves that folder. Delete it to remove your data.

Start with `ENODIA_LOG=info enodia` to see logs. They are off by default and never hold
credentials or terminal content.
