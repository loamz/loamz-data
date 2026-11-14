#!/usr/bin/env bash
# The lead's one command per branch: merge it into main, check the result, and say plainly whether it passed.
#   scripts/integrate.sh task/console-mlflow            merge, then scripts/full-check.sh --quick
#   scripts/integrate.sh task/workflows --full          merge, then the full check (worker and smoke)
# On a failure the merge stays, so you can fix forward; the commit to go back to is printed.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
branch=${1:?usage: scripts/integrate.sh task/<name> [--full]}
mode="--quick"; [ "${2:-}" = "--full" ] && mode=""
[ "$(git rev-parse --abbrev-ref HEAD)" = main ] || { echo "run this on main"; exit 2; }
[ -z "$(git status --porcelain)" ] || { echo "main has uncommitted changes"; exit 2; }
before=$(git rev-parse --short HEAD)
git merge --no-edit -m "Merge $branch" "$branch" || { echo "conflicts: fix them, commit, then run scripts/full-check.sh"; exit 1; }
if scripts/full-check.sh $mode; then echo "INTEGRATED $branch (main was $before)"; else echo "FAILED after merging $branch: to undo, git reset --hard $before"; exit 1; fi
