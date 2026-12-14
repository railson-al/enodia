#!/usr/bin/env bash
# Runs a command against a disposable OpenSSH container.
#
#   scripts/with-openssh.sh cargo test --workspace -- --include-ignored
#
# Exports ENODIA_TEST_SSH_PORT, ENODIA_TEST_SSH_CONTAINER and
# ENODIA_TEST_SSH_KEY (an ephemeral private key authorised for `tester`).
# Set ENODIA_FIXTURE_BRIDGE=1 when the Docker daemon cannot publish ports.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
image=enodia-test-openssh
name="enodia-openssh-$$"
port=${ENODIA_TEST_SSH_PORT:-$((20000 + RANDOM % 10000))}
work=$(mktemp -d)
bridge_pid=

cleanup() {
  [ -n "$bridge_pid" ] && kill "$bridge_pid" 2>/dev/null || true
  docker rm -f "$name" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT INT TERM

docker image inspect "$image" >/dev/null 2>&1 || docker build -t "$image" "$root/tests/fixtures/openssh"
ssh-keygen -q -t ed25519 -N '' -C enodia-test -f "$work/key"

publish=(-p "127.0.0.1:$port:22")
[ -n "${ENODIA_FIXTURE_BRIDGE:-}" ] && publish=()
docker run -d --rm --name "$name" -e "AUTHORIZED_KEYS=$(cat "$work/key.pub")" "${publish[@]}" "$image" >/dev/null
if [ -n "${ENODIA_FIXTURE_BRIDGE:-}" ]; then
  python3 "$root/scripts/stdio-bridge.py" "$port" "$name" &
  bridge_pid=$!
fi

for _ in $(seq 50); do
  if ssh-keyscan -T 2 -p "$port" 127.0.0.1 2>/dev/null | grep -q ssh-ed25519; then ready=1; break; fi
  sleep 0.2
done
[ -n "${ready:-}" ] || { echo "OpenSSH fixture did not become reachable" >&2; docker logs "$name" >&2; exit 1; }

export ENODIA_TEST_SSH_PORT=$port ENODIA_TEST_SSH_CONTAINER=$name ENODIA_TEST_SSH_KEY=$work/key
"$@"
