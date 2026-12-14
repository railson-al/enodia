# Releasing

The workflow [release.yml](../.github/workflows/release.yml) builds installers, checksums,
SBOMs and licence texts for a `v*` tag or on demand. It keeps them as workflow artifacts and
**publishes nothing**. A person does that after the checks below.

## Before the first public release

These need a person and are all open:

- [ ] Independent review of the vault, sync, pairing, revocation and relay ([threat model](threat-model.md)).
- [ ] Licence and contribution terms ([ADR-007](adr/007-license.md)).
- [ ] CI green on macOS and Windows, and each installer tried on a clean machine.
- [ ] Docker installation on a clean VPS, with TLS, backup and restore.
- [ ] Direct sync between two real machines, on a LAN and across the internet.
- [ ] Signing accounts for macOS and Windows.
- [ ] Private vulnerability reports turned on in the GitHub repository.
- [ ] Decision on the memory goal ([benchmarks](benchmarks/README.md)).

## Every release

1. Set the version in `Cargo.toml`, `apps/desktop/package.json` and `tauri.conf.json`.
2. Update [CHANGELOG.md](../CHANGELOG.md). Say if the database or the sync protocol changes.
3. Run everything in [CONTRIBUTING.md](../CONTRIBUTING.md#check-a-change) and the benchmark.
4. `cargo deny check` and `pnpm audit`.
5. Tag, wait for the workflow, download the artifacts.
6. Install over the previous version on each system. Check that hosts, keys and layout are still there.
7. Publish the installers with their `SHA256SUMS-*`, SBOMs and `THIRD-PARTY-NOTICES.txt`.

Users check a download with `sha256sum -c SHA256SUMS-linux-x64 --ignore-missing`. A checksum
from the same page detects a damaged file, not a replaced one. Only a signature does that.

## Signing

Tauri signs when its [macOS](https://v2.tauri.app/distribute/sign/macos/) or
[Windows](https://v2.tauri.app/distribute/sign/windows/) settings are present. Keep the
credentials as secrets of a protected GitHub environment. They are not set up.

## Going back

Publish the previous version again under a new number; do not replace files of a release.
Databases changed by the withdrawn version are restored as described for the
[app](user-guide.md#upgrade-go-back-remove) and the [server](self-hosting.md#backup-restore-and-upgrade).
