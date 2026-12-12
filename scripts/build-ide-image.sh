#!/usr/bin/env bash
# Builds the Workspace editor image `loamz-ide:dev` from deploy/ide/Dockerfile with the current sdk/ and the Loamz extension.
#   scripts/build-ide-image.sh
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-editor-extension.sh >/dev/null
stage=$(mktemp -d); trap 'rm -rf "$stage"' EXIT
cp deploy/ide/Dockerfile deploy/ide/settings.json deploy/ide/start.sh deploy/ide/sync.sh deploy/ide/identity.sh deploy/ide/defaults.json deploy/ide/loamz-icon.svg deploy/ide/uv.txt deploy/ide/requirements.txt "$stage/"
cp editor-extension/loamz.vsix "$stage/"
cp editor-extension/media/icon.png "$stage/icon-192.png"
mkdir "$stage/sdk"; cp -r sdk/pyproject.toml sdk/README.md sdk/src "$stage/sdk/"
docker build -t "${1:-loamz-ide:dev}" "$stage"
