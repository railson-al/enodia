# ADR-003: Vault, key hierarchy, backup

Status: proposed, implemented. **Independent review required before any public release.** · 2026-12-14

## Keys

```text
Vault Master Key (VMK, 256-bit, CSPRNG)
├─ wrapped by slot "password": Argon2id(master password, salt) → KEK
├─ wrapped by slot "keychain": random 256-bit KEK stored in the OS key store
└─ HKDF-SHA256(VMK, "enodia/records/v1") → record key
```

- Wrapping and records use XChaCha20-Poly1305 with a random 192-bit nonce.
- Argon2id: 64 MiB, t=3, p=4 (≈200 ms on the reference machine). Parameters are
  stored with the slot, bounded on read, so they can be raised later.
- Record AAD binds format version, record kind and id, so a ciphertext cannot be
  moved to another row. Slot AAD binds the slot kind and its KDF parameters.
- At least one slot always exists. There is no plaintext fallback: without a key
  store the user must set a master password.

## Storage

All library records share one `records` table instead of the per-entity tables in
the architecture proposal. Only id, kind, revision and causal metadata are in the
clear; relations, names, tags and fingerprints stay inside the ciphertext. This
leaks less structure and gives sync one uniform unit. Search happens in memory
after unlock. An attacker with the file learns how many records of each kind exist.

## Locking

Locking zeroizes the in-memory keys. Open sessions continue (and say so) unless the
user chose to close them. New connections, reads of the library and credential
operations fail with `vault_locked`. Zeroization is best effort: copies may remain
in allocator or swap memory.

## Backup

A backup is one file encrypted with its own passphrase (Argon2id → XChaCha20-Poly1305),
independent of the OS key store. It contains the library records, not sync
membership: a restored profile is a new device. Losing every unlock method and every
backup passphrase makes the data unrecoverable, and the UI says so.

## Not protected

Malware running as the user on an unlocked device.
