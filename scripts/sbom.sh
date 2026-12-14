#!/usr/bin/env bash
# Writes CycloneDX SBOMs and the licence texts of everything we ship into a directory.
# Needs cargo-cyclonedx, pnpm and Python 3.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:?usage: scripts/sbom.sh OUTPUT_DIRECTORY}
mkdir -p "$out"
out=$(realpath "$out")

for member in enodia-desktop:apps/desktop/src-tauri enodia-server:apps/server; do
  name=${member%%:*} path=${member#*:}
  cargo cyclonedx --quiet --format json --target all \
    --manifest-path "$path/Cargo.toml" --override-filename "$name.cdx"
  # Workspace members are named by path. Do not publish where they were built.
  sed "s#$PWD#/enodia#g" "$path/$name.cdx.json" > "$out/$name.cdx.json"
done
# cargo-cyclonedx writes one file per workspace member, we only ship two.
find crates apps -name 'enodia-*.cdx.json' -not -path '*/node_modules/*' -delete

pnpm --dir apps/desktop sbom --sbom-format cyclonedx --prod > "$out/enodia-frontend.cdx.json"
python3 scripts/notices.py > "$out/THIRD-PARTY-NOTICES.txt"
