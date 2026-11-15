#!/bin/sh
# Keeps /home/workspace/Home and /home/workspace/Shared in step with the person's volumes, both ways, over WebDAV with their own editor token
# (so every file operation is authorized and audited like any file). Newest change wins; the older copy is kept beside it as "name.conflict1".
# A folder is only a folder while a file is in it (WebDAV here keeps no empty folders). The server stamps a file with the time it was uploaded, so
# every file looks changed after a pass: --force turns off that safety stop, and --check-access (the marker file on both sides) stands in for it
# against an unreachable or empty side.
BASE="$LOAMZ_URL/api/v1/workspaces/$LOAMZ_WORKSPACE"
export RCLONE_CONFIG_LOAMZ_TYPE=webdav RCLONE_CONFIG_LOAMZ_URL="$BASE/dav" RCLONE_CONFIG_LOAMZ_VENDOR=other
export RCLONE_CONFIG_LOAMZ_BEARER_TOKEN_COMMAND="cat ${LOAMZ_TOKEN_FILE:-/run/loamz/token}"
STATE=/home/workspace/.openvscode-server/sync
mkdir -p "$STATE"
log() { echo "$(date -u +%FT%TZ) $*"; }

# Wait for the token (the server writes it just after the container starts) and make the places if they are missing.
until [ -s "${LOAMZ_TOKEN_FILE:-/run/loamz/token}" ] && curl -fsS -m 20 -X PUT -H "Authorization: Bearer $(cat "${LOAMZ_TOKEN_FILE:-/run/loamz/token}")" "$BASE/workspace-files" >/dev/null 2>&1; do sleep 2; done
log "sync starts"

one() { # name remote-folder local-folder
  # rclone bisync refuses an empty side, and a folder with no file is not kept: every synced folder holds this small marker.
  [ -e "$3/.loamz-keep" ] || echo "kept so the folder is never empty" > "$3/.loamz-keep"
  first=""
  if [ ! -f "$STATE/$1.done" ]; then
    first="--resync"
    # the marker must be on both sides before the first merge (it is what the access check looks for)
    rclone copyto --ignore-existing "$3/.loamz-keep" "loamz:$2/.loamz-keep" -q 2>/dev/null || true
  fi
  if rclone bisync "loamz:$2" "$3" $first --workdir "$STATE/$1" --conflict-resolve newer --conflict-loser num \
       --resilient --recover --max-lock 2m --check-access --check-filename .loamz-keep --force --modify-window 3s --create-empty-src-dirs=false --exclude ".git/objects/**" --exclude "__pycache__/**" --exclude "*.pyc" \
       --exclude ".ipynb_checkpoints/**" --exclude ".venv/**" --exclude "node_modules/**" --timeout 30s --retries 1 -q; then
    touch "$STATE/$1.done"
  else
    log "$1: a sync pass failed; the next pass starts from both sides again"
    # A failed pass leaves state that cannot be trusted: the next pass merges both sides afresh (nothing is deleted by that; a file deleted
    # on one side since the last good pass may come back).
    rm -rf "$STATE/$1" "$STATE/$1.done"
  fi
}

while true; do
  one shared shared /home/workspace/Shared
  one home home /home/workspace/Home
  sleep 5
done
