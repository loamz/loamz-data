#!/usr/bin/env python3
"""Writes the licence texts of every library compiled into the server and the runner, to ship beside the binaries."""

import json
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent


def cargo(*args: str) -> str:
    return subprocess.run(["cargo", *args], cwd=root, check=True, capture_output=True, text=True).stdout


meta = json.loads(cargo("metadata", "--format-version", "1", "--locked"))
packages = {(p["name"], p["version"]): p for p in meta["packages"]}
tree = cargo("tree", "--locked", "-p", "loamz-data-server", "-p", "loamz-runner", "-e", "normal", "--prefix", "none", "-f", "{p}")
used = sorted({(name, version.removeprefix("v")) for name, version, *_ in (line.split() for line in tree.splitlines() if line)})

print("Third-party libraries compiled into the Loamz Data server and runner.")
for key in used:
    package = packages[key]
    if package["source"] is None:  # our own crates
        continue
    print(f"\n{'=' * 80}\n{key[0]} {key[1]} ({package['license']})\n{package['repository'] or ''}")
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE")))
    for file in files:
        print(f"\n--- {file.name}\n{file.read_text(errors='replace').strip()}")
    if not files:
        print(f"Authors: {', '.join(package['authors']) or 'see the repository'}")
