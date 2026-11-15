#!/bin/sh
# A person's home survives image updates, so what the image owns is put back every time the editor starts: the Loamz extension (its newest
# build) and the default settings. Everything else in the home (their files, their own extensions, their own settings) is left alone.
set -e
ROOT="${OPENVSCODE_SERVER_ROOT:-/home/.openvscode-server}"
DATA=/home/workspace/.openvscode-server/data
mkdir -p "$DATA/Machine" "$DATA/User"
cp /opt/ide-settings.json "$DATA/Machine/settings.json"
[ -f "$DATA/User/settings.json" ] || cp /opt/ide-settings.json "$DATA/User/settings.json"
"$ROOT/bin/openvscode-server" --install-extension /opt/loamz.vsix --force >/dev/null 2>&1 || true
# Home and Shared are folders of volumes: kept in step in the background while the editor runs.
mkdir -p /home/workspace/Home /home/workspace/Shared
if [ -n "${LOAMZ_URL:-}" ]; then /bin/sh /opt/sync.sh >>/home/workspace/.loamz-sync.log 2>&1 & fi
if [ -n "${LOAMZ_URL:-}" ]; then /bin/sh /opt/identity.sh >>/home/workspace/.loamz-sync.log 2>&1 & fi
exec "$ROOT/bin/openvscode-server" --host 0.0.0.0 --server-base-path /ide --default-folder /home/workspace --without-connection-token --disable-workspace-trust "$@"
