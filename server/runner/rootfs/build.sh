#!/usr/bin/env bash
# Builds a sandbox root filesystem and unpacks it into a folder. Needs docker, and the machine's own architecture is what it builds
# for, so run it on each kind of compute machine.
#   server/runner/rootfs/build.sh [folder]            Python and DuckDB, for SQL and jobs   (default ~/.cache/loamz/rootfs)
#   server/runner/rootfs/build.sh --serving [folder]  Python, MLflow's scoring server and scikit-learn, for models
#                                                     (default ~/.cache/loamz/rootfs-serving; the agent's LOAMZ_SERVING_ROOTFS)
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
if [ "${1:-}" = "--serving" ]; then
  shift
  dest=${1:-$HOME/.cache/loamz/rootfs-serving}
  image=loamz-serving-rootfs
  docker build --quiet -t "$image" -f "$here/Dockerfile.serving" "$here" >/dev/null
  needs=usr/local/bin/mlflow
  what="serving root filesystem"
else
  dest=${1:-$HOME/.cache/loamz/rootfs}
  duckdb=${DUCKDB_VERSION:-2.0.0}
  image=loamz-sandbox-rootfs
  docker build --quiet -t "$image" --build-arg "DUCKDB_VERSION=$duckdb" "$here" >/dev/null
  needs=usr/local/bin/python3
  what="root filesystem (DuckDB $duckdb)"
fi
id=$(docker create "$image")
trap 'docker rm "$id" >/dev/null' EXIT
rm -rf "$dest" && mkdir -p "$dest"
# Device nodes are made by the sandbox itself, and cannot be unpacked without root.
docker export "$id" | tar -x -C "$dest" --exclude='dev/*' --no-same-owner 2>/dev/null || true
test -x "$dest/$needs" || { echo "the root filesystem is incomplete" >&2; exit 1; }
echo "$what ready in $dest"
