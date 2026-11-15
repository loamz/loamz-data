#!/bin/sh
# Commits made in the editor are the person's own: once the editor has its token, git's name and email are theirs (unless they set their own).
for _ in $(seq 1 60); do [ -s "${LOAMZ_TOKEN_FILE:-/run/loamz/token}" ] && break; sleep 2; done
[ -n "$(git config --global user.name || true)" ] && [ -n "$(git config --global user.email || true)" ] && exit 0
who=$(loamz whoami --json 2>/dev/null) || exit 0
name=$(printf %s "$who" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("name",""))')
email=$(printf %s "$who" | python3 -c 'import json,sys; print(json.load(sys.stdin).get("email",""))')
[ -n "$(git config --global user.name || true)" ] || { [ -z "$name" ] || git config --global user.name "$name"; }
[ -n "$(git config --global user.email || true)" ] || { [ -z "$email" ] || git config --global user.email "$email"; }
