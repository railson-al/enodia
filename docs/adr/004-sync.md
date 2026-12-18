# ADR-004: End-to-end encrypted sync, pairing, revocation

Status: proposed. · 2026-12-14

## Identities and keys

Each device has an Ed25519 signing key and an X25519 key, both stored sealed by the
vault. Devices that sync together share a *key ring*: random 256-bit epoch keys
identified by `(number, id)`. The highest pair encrypts new changes; old keys only
decrypt. Sync keys are unrelated to the vault master key.

## Envelope

`op_id, entity_id, control, device_id, sequence, version, epoch, schema, nonce,
ciphertext, signature`. `version` is a version vector. `entity_id` is derived with the
group's first key, because some record ids come from a host address and a server could
guess them. The record kind is inside the ciphertext; `control` only marks membership
and key changes, which are never compacted. Every field except nonce,
ciphertext and signature is AAD. The signature covers a domain-separated canonical
encoding (postcard over a fixed struct with ordered maps). Receivers verify signer,
signature and AAD before changing anything.

## Merge

- Dominated or repeated operation: ignored. Dominating operation: applied.
- Concurrent operations with equal content: versions merge silently.
- Concurrent operations with different content: the local version stays current and the
  other is stored as a conflict for the user. Resolving writes a version that dominates
  both. Wall-clock time is never used.
- Deletes are tombstones with a version, so old edits cannot resurrect a record.

## Pairing

The inviting device creates a 128-bit random secret shown as a code, valid for ten
minutes and one use. Both devices run `Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s` (via
`snow`) keyed by it, over the server mailbox or an Iroh stream. The code never
reaches the server, which only sees a mailbox id derived from it. Both show a short
code derived from the handshake hash and the inviting user must approve. Only then are
the key ring and roster sent.

## Roster and revocation

The roster is replicated as signed envelopes. Revocation marks the device revoked,
records the last accepted sequence, creates a new epoch and seals its key to each
remaining device (libsodium-style sealed box). Revoked devices keep what they already
downloaded; the UI says so.

The bound is the highest sequence this device accepted from the revoked device, never a
number taken from record versions. Each device keeps that mark for every member in its
sealed state, outside the compacted log. A revoked device's change is accepted only if
its sequence is above the mark and at most the bound. No device revokes itself. Revoking
an already revoked device again lowers a bound that is too high.

- Revocation wins over everything concurrent, including what the device added after the
  last accepted change. A revoked device's revocation of the device that revoked it still
  counts if it was concurrent, meaning its bound predates that revocation. Both end up
  revoked, in any order of arrival.
- A Grant or Revoke may add an epoch only if its number is at most one above the highest
  known; otherwise it waits in quarantine. AddDevice does not announce epochs. The author
  of a key counts as holding it, so a key introduced by a revoked device is replaced.
- A change never lowers its author's own version entry. A device quarantines changes
  that claim more of its own history than it wrote.
- A device that had already accepted later changes writes them again as its own, so all
  devices still converge. A trusted device that has not heard of the revocation can
  therefore still be fed by the revoked one, but not through the server.
- If a key turns out to be known by a revoked device, because of concurrent membership
  changes, the first device that notices makes a new one.
- A device that was added while offline receives missing keys from whoever made them or
  added it.

## Server

Devices sign in by signing a one-use challenge bound to the server's host name, and get a
one-hour token stored only as a hash. The server checks signatures, drops what a newer
version replaces and enforces quotas. The devices decide who is a member; the server
follows.

The server records who registered and who revoked each device. A device revoked by
another device that is still active may sign in only to revoke that device back; then
both stay revoked. Revocations made by the device itself, by the operator, or of a device
whose registering device is revoked cannot be contested. The server refuses to relay
envelopes whose author is revoked, whoever pushes them, and never compacts control
envelopes: the log marks them, and compaction only considers record envelopes.

Devices register missing members before they push, and revoke at the server only after
the push, so the signed Revoke is in the log before the revoked device can contest. They
revoke revoked members first, then server devices that are not group members once these
have been outside the group for 30 minutes (an invite registers the new device before
the roster names it).

## Known limits

Two devices that revoke each other at the same moment both end up revoked.

A member can still write a too-high version entry for a third device, which hides that
device's later edits to the record on the devices that accepted it. Fixing this needs a
change to the envelope format. A device that has not yet seen a revoked device's latest
accepted change accepts that device's unseen changes up to the bound. With direct sync,
an older change from a revoked device that arrives after a newer one is refused. A device
that joins after a revocation cannot tell reused sequences from before it joined.

The server does not cascade a revocation to devices the revoked device registered: it
cannot tell them from devices that are in the group. Devices revoke server registrations
that are not group members, after 30 minutes.

A malicious server can withhold changes. A new device without a checkpoint cannot
detect a rolled-back server. There is no forward secrecy inside an epoch.
