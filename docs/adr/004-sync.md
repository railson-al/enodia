# ADR-004: End-to-end encrypted sync, pairing, revocation

Status: proposed. **Independent review required before any public release.** · 2026-12-14

## Identities and keys

Each device has an Ed25519 signing key and an X25519 key, both stored sealed by the
vault. Devices that sync together share a *key ring*: random 256-bit epoch keys
identified by `(number, id)`. The highest pair encrypts new changes; old keys only
decrypt. Sync keys are unrelated to the vault master key.

## Envelope

`op_id, entity_id, entity_type, device_id, sequence, version, epoch, schema, nonce,
ciphertext, signature`. `version` is a version vector. Every field except nonce,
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
`snow`) keyed by it, over the server mailbox or an Iroh stream. Both show a short
code derived from the handshake hash and the inviting user must approve. Only then are
the key ring and roster sent.

## Roster and revocation

The roster is replicated as signed envelopes. Revocation marks the device revoked,
records the last accepted sequence, creates a new epoch and seals its key to each
remaining device (libsodium-style sealed box). Revoked devices keep what they already
downloaded; the UI says so.

## Known limits

A malicious server can withhold changes. A new device without a checkpoint cannot
detect a rolled-back server. There is no forward secrecy inside an epoch.
