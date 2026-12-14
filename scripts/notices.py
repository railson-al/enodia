"""Prints the licence texts of every crate and npm package we ship, each text once."""
import json
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SHIPPED = {"enodia-desktop", "enodia-server"}


def run(*command, cwd=ROOT):
    return json.loads(subprocess.run(command, cwd=cwd, check=True, capture_output=True).stdout)


def crates():
    data = run("cargo", "metadata", "--format-version", "1", "--locked")
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    queue = [i for i, p in packages.items() if p["name"] in SHIPPED]
    seen = set(queue)
    while queue:
        for dep in nodes[queue.pop()]["deps"]:
            # Tests and build tools are not part of what we ship.
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                queue.append(dep["pkg"])
    for package in (packages[i] for i in seen):
        if package["source"]:
            yield package["name"], package["version"], package["license"], Path(package["manifest_path"]).parent


def npm():
    listing = run("pnpm", "licenses", "list", "--prod", "--json", cwd=ROOT / "apps/desktop")
    for license_id, entries in listing.items():
        for entry in entries:
            for version, path in zip(entry["versions"], entry["paths"]):
                yield entry["name"], version, license_id, Path(path)


texts, missing = defaultdict(list), []
for name, version, license_id, directory in sorted({*crates(), *npm()}, key=str):
    files = [f for f in sorted(directory.iterdir()) if f.is_file()
             and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))]
    label = f"{name} {version} ({license_id})"
    for file in files:
        texts[file.read_text(errors="replace").strip()].append(label)
    if not files:
        missing.append(label)

for text, users in sorted(texts.items(), key=lambda item: item[1]):
    print("=" * 80, *dict.fromkeys(users), "-" * 80, text, "", sep="\n")
if missing:
    print("=" * 80, "Packages that ship no licence file, under the licence they declare:", *missing, sep="\n")
print(f"{len(texts)} texts, {len(missing)} packages without one", file=sys.stderr)
