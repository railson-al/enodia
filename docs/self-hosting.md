# Self-hosting the Enodia server

The server is optional. It lets your own devices sync, and can also forward SSH or keep
sessions open if you turn that on. One server is for one person.

## What the server can see

| Mode | Default | The server can |
|---|---|---|
| Sync Only | on | Store encrypted changes. It sees device ids, sizes and times, never content. |
| Relay | off | See which listed host you connect to and how much data moves. SSH stays encrypted to your computer. |
| Managed Sessions | off | Read and change everything in those sessions, and the credential you send to open them. |

## Install with Docker Compose

You need Docker, a domain name that points to the machine, and ports 80 and 443 open.

```sh
git clone https://github.com/railson-al/enodia && cd enodia/deploy
cp .env.example .env        # set ENODIA_HOST
docker compose up -d --build
docker compose exec enodia enodia-server setup-token
```

There is no default password. The last command prints a token that registers one device and
then stops working. In the app open **Sync & Devices → Connect to a new server** and enter
the address and the token. Add your other devices from there with a pairing code.

The container runs as an unprivileged user with a read-only file system and no
capabilities. Only Caddy is exposed, and it handles TLS.

### Without Docker

```sh
cargo build --release --locked -p enodia-server
ENODIA_DATA=/var/lib/enodia ENODIA_PUBLIC_URL=https://enodia.example.com enodia-server
```

Run it as its own user behind a reverse proxy that terminates TLS and supports WebSocket.
The app refuses plain HTTP except on the same computer.

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `ENODIA_PUBLIC_URL` | `http://127.0.0.1:8470` | Address the app uses. Devices sign in to exactly this name. |
| `ENODIA_LISTEN` | `127.0.0.1:8470` | Local address. |
| `ENODIA_DATA` | `data` | Directory of the database. |
| `ENODIA_BEHIND_PROXY` | `false` | Read the client address from `X-Forwarded-For`, for rate limits. Set it whenever a proxy is in front: without it every client shares one address, and so one request-slot cap and one rate budget. Only set it if nothing but your proxy can reach the server. |
| `ENODIA_STORAGE_MB` | `512` | Limit for encrypted changes. |
| `ENODIA_RELAY` | `false` | Allow the relay. |
| `ENODIA_MANAGED_SESSIONS` | `false` | Allow managed sessions. |
| `ENODIA_DESTINATIONS` | empty | `host:port` list, separated by commas, for both features. The host must be written as in the app. |
| `ENODIA_PRIVATE_DESTINATIONS` | `false` | Also allow listed hosts with private addresses. |
| `ENODIA_SESSION_TTL_HOURS` | `24` | When a session nobody uses ends. At most 168. |
| `ENODIA_LOG` | `info` | Log level. Logs never hold content, tokens or credentials. |

The relay and managed sessions connect only to hosts in `ENODIA_DESTINATIONS`. Loopback,
link-local and cloud metadata addresses are refused even if listed.

Managed sessions end when the server restarts. Use tmux on the host if a session must
survive that.

## Devices

Revoke a lost device in the app, on any other device. This changes the encryption key for
everything that follows. It cannot erase what the device already downloaded, so also
replace the passwords and keys it had.

`enodia-server devices` and `enodia-server revoke ID` work without the app. They only close
the door on this server and do not change the encryption key: revoke in the app too.

`enodia-server devices` also shows `added-by` and `revoked-by`. The app revokes server devices
that are not group members 30 minutes after it first sees them. Revoke by hand any active
device that no group member registered, or that a revoked device registered.

A device revoked by another device that is still active may sign in only to revoke that
device back; both then stay revoked. This is the mutual revocation of ADR-004.

If you lose every device, the data on the server cannot be decrypted. Keep an encrypted
backup from **Settings → Backup**.

## Backup, restore and upgrade

```sh
docker compose exec enodia enodia-server backup /data/backup.db
docker compose cp enodia:/data/backup.db ./enodia-backup.db
docker compose exec enodia enodia-server devices   # sanity check
```

To restore, stop the server, replace the database and start it again:

```sh
docker compose stop enodia
docker compose run --rm --no-deps --entrypoint sh -v "$PWD:/restore:ro" enodia \
  -c 'rm -f /data/server.db-wal /data/server.db-shm && cp /restore/enodia-backup.db /data/server.db'
docker compose start enodia
```

Devices notice that the server went back in time, say so, and send what it lost.

Before an upgrade make a backup. Then run `git pull && docker compose up -d --build`. The
server keeps a copy of the old database as `/data/server.pre-migration.db` when its format
changes. To go back, restore that copy and start the previous version.

The first start after upgrading from 0.1.0 reads the existing log once, to mark which entries
are membership and key changes. These are never compacted.
