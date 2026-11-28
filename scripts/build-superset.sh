#!/usr/bin/env bash
# Builds the Superset that Loamz runs into ~/.cache/loamz/superset-venv-7, from the Apache source release (7.0 is not on PyPI yet): the checksum is
# checked, the frontend built with Node 24+ (nvm), then installed with the release's own pins. Takes a while and some GB of memory.
#   scripts/build-superset.sh [version]     default 7.0.0rc3
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
version=${1:-7.0.0rc3}
cache=${LOAMZ_CACHE:-$HOME/.cache/loamz}
build=$cache/superset-build
base=https://dist.apache.org/repos/dist/dev/superset/$version
file=apache_superset-$version-source.tar.gz
mkdir -p "$build" && cd "$build"
curl -sSfO "$base/$file"
want=$(curl -sSf "$base/$file.sha512" | tr -d ' \n' | grep -oiE '[0-9A-F]{128}$' | tr 'A-F' 'a-f')
got=$(sha512sum "$file" | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "the checksum does not match: $file" >&2; exit 1; }
tar xzf "$file"
cd "apache_superset-$version"
set +u; . "$HOME/.nvm/nvm.sh"; nvm use 26 >/dev/null || nvm install 26; set -u
(cd superset-frontend && NODE_OPTIONS=--max-old-space-size=8192 nice npm ci --no-audit --no-fund && nice npm run build)
# The packages, kept for the server (loamz-deploy installs these): the wheels and the pins they were installed with.
rm -rf "$build/dist" && mkdir -p "$build/dist"
uv build -q --wheel -o "$build/dist" . && uv build -q --wheel -o "$build/dist" ./superset-core
grep -v '^-e ' requirements/base.txt >"$build/dist/pins.txt"
uv venv --clear --python 3.12 "$cache/superset-venv-7"
export VIRTUAL_ENV=$cache/superset-venv-7
uv pip install -c "$build/dist/pins.txt" "$build"/dist/*.whl rich cachetools
uv pip install -e "$repo/sdk"
# Our extensions (SQL Lab's compute picker), with Superset's own extension tool from the same release.
uv venv -q --clear --python 3.12 "$cache/superset-ext-venv"
VIRTUAL_ENV=$cache/superset-ext-venv uv pip install -q ./superset-core ./superset-extensions-cli
mkdir -p "$build/extensions" && rm -f "$build/extensions"/*.supx
(cd "$repo/deploy/superset/extensions/compute-picker" && "$cache/superset-ext-venv/bin/superset-extensions" bundle -o "$build/extensions/")
echo "built Superset $version into $cache/superset-venv-7; packages for the server in $build/dist and $build/extensions"
