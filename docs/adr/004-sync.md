# ADR-004: End-to-end encrypted sync, pairing, revocation

Status: proposed. **Independent review required before any public release.** · 2026-12-14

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

- Revocation wins over everything concurrent, including what the device added after the
  last accepted change.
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

## Known limits

Two devices that revoke each other at the same moment both end up revoked.

A malicious server can withhold changes. A new device without a checkpoint cannot
detect a rolled-back server. There is no forward secrecy inside an epoch.
