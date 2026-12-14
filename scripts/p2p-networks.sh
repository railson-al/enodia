#!/usr/bin/env bash
# Direct sync between containers, which have their own network stacks:
#
#   1. two devices on one network, as on a LAN;
#   2. two devices on networks without a route, where it must fail;
#   3. the same two with a self-hosted relay that both reach over TLS.
#
# The third one needs IROH_RELAY, the path of an `iroh-relay` 1.7 binary built
# with `--features server`.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
image=enodia-test-openssh
id=enodia-p2p-$$
work=$(mktemp -d)

cleanup() {
  docker rm -f "$id-host" "$id-guest" "$id-relay" >/dev/null 2>&1 || true
  docker network rm "$id-one" "$id-two" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT INT TERM

docker image inspect "$image" >/dev/null 2>&1 || docker build -t "$image" "$root/tests/fixtures/openssh"
cargo build -q --manifest-path "$root/Cargo.toml" -p enodia-p2p --example lan
binary=$root/target/debug/examples/lan
docker network create --internal "$id-one" >/dev/null
docker network create --internal "$id-two" >/dev/null

machine() { # name network
  docker rm -f "$id-$1" >/dev/null 2>&1 || true
  docker run -d --name "$id-$1" --network "$id-$2" --entrypoint sleep "$image" 600 >/dev/null
  docker cp -q "$binary" "$id-$1:/lan"
}

address_of() { docker inspect -f "{{(index .NetworkSettings.Networks \"$id-$2\").IPAddress}}" "$id-$1"; }

start_host() { # env... -- relay
  docker exec "$@" >"$work/host" 2>&1 &
  host=$!
  for _ in $(seq 100); do grep -q ADDRESS "$work/host" && return; sleep 0.1; done
  cat "$work/host" >&2
  return 1
}
code() { sed -n 's/^CODE //p' "$work/host"; }
address() { sed -n 's/^ADDRESS //p' "$work/host"; }

echo "== one network"
machine host one
machine guest one
start_host "$id-host" /lan host
echo "address: $(address)"
docker exec "$id-guest" /lan join "$(code)" "$(address)" || { cat "$work/host" >&2; exit 1; }
wait "$host"
grep "HOST OK" "$work/host"

echo "== two networks without a route"
machine host one
machine guest two
start_host "$id-host" /lan host
if docker exec "$id-guest" /lan join "$(code)" "$(address)" >"$work/guest" 2>&1; then
  echo "must not connect" >&2
  exit 1
fi
grep -o "The other device did not answer" "$work/guest"
docker rm -f "$id-host" >/dev/null
wait "$host" || true

[ -n "${IROH_RELAY:-}" ] || { echo "== relay skipped: set IROH_RELAY"; exit 0; }
echo "== two networks and a self-hosted relay"
machine host one
docker run -d --name "$id-relay" --network "$id-one" --entrypoint sleep "$image" 600 >/dev/null
docker network connect "$id-two" "$id-relay"
one=$(address_of relay one)
two=$(address_of relay two)
# Both know the relay by name, as they would through DNS.
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 2 -keyout "$work/key.pem" -out "$work/cert.pem" \
  -subj "/CN=relay.test" -addext "subjectAltName=DNS:relay.test" -addext "basicConstraints=critical,CA:FALSE" 2>/dev/null
cat >"$work/relay.toml" <<EOF
enable_relay = true
http_bind_addr = "0.0.0.0:80"
enable_quic_addr_discovery = false
enable_metrics = false
[tls]
https_bind_addr = "0.0.0.0:443"
hostname = ["relay.test"]
cert_mode = "Manual"
manual_cert_path = "/cert.pem"
manual_key_path = "/key.pem"
EOF
for file in cert.pem key.pem relay.toml; do docker cp -q "$work/$file" "$id-relay:/$file"; done
docker cp -q "$IROH_RELAY" "$id-relay:/iroh-relay"
docker exec "$id-relay" /iroh-relay --config-path /relay.toml >"$work/relay" 2>&1 &
sleep 2
trusted=(-e SSL_CERT_FILE=/cert.pem)
for machine in host guest; do
  docker cp -q "$work/cert.pem" "$id-$machine:/cert.pem"
done
docker exec -u 0 "$id-host" sh -c "echo '$one relay.test' >>/etc/hosts"
docker exec -u 0 "$id-guest" sh -c "echo '$two relay.test' >>/etc/hosts"
start_host "${trusted[@]}" "$id-host" /lan host https://relay.test
echo "address: $(address)"
docker exec "${trusted[@]}" "$id-guest" /lan join "$(code)" "$(address)" || { cat "$work/relay" >&2; exit 1; }
wait "$host"
grep "HOST OK" "$work/host"
