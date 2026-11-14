#!/usr/bin/env bash
# Builds the Loamz editor extension and packages it as editor-extension/loamz.vsix.
#   scripts/build-editor-extension.sh          typecheck, test, bundle, package
#   scripts/build-editor-extension.sh --quick  bundle and package only
# Install it into an editor: openvscode-server --install-extension loamz.vsix
set -euo pipefail
cd "$(dirname "$0")/../editor-extension"
pnpm install --frozen-lockfile
if [ "${1:-}" != "--quick" ]; then
  pnpm run typecheck
  pnpm run test
fi
pnpm run package
ls -l loamz.vsix
