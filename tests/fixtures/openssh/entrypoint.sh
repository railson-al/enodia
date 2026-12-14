#!/bin/sh
# Host keys and authorised keys are created at run time so that no key
# material is ever baked into the image.
set -eu
id sshd >/dev/null 2>&1 || useradd --system --no-create-home --home-dir /run/sshd --shell /usr/sbin/nologin sshd
mkdir -p /run/sshd
ssh-keygen -A >/dev/null
if [ -n "${AUTHORIZED_KEYS:-}" ]; then
  printf '%s\n' "$AUTHORIZED_KEYS" > /home/tester/.ssh/authorized_keys
  chown tester:tester /home/tester/.ssh/authorized_keys
  chmod 600 /home/tester/.ssh/authorized_keys
fi
# Tests stop before logging in on purpose, which sshd would punish as an attack.
exec /usr/sbin/sshd -D -e -f /dev/null \
  -o PasswordAuthentication=yes -o PermitRootLogin=no -o UsePAM=no \
  -o MaxStartups=100:30:200 -o MaxSessions=50 -o PerSourcePenalties=no \
  -o "Subsystem=sftp internal-sftp"
