#!/usr/bin/env bash
# A Polars Nanook compute on this machine, for CI: a Python with the pinned packages, a Ray head, and the agent's LOAMZ_NANOOK_* settings
# (appended to $GITHUB_ENV, else printed). Needs uv, and the Polars service account in NANOOK_CLIENT_ID and NANOOK_CLIENT_SECRET.
set -euo pipefail
: "${NANOOK_CLIENT_ID:?set the Polars service account (a pull request from a fork does not get it)}" "${NANOOK_CLIENT_SECRET:?}"
dir=${LOAMZ_CACHE:-$HOME/.cache/loamz}/nanook
mkdir -p "$dir"
# The same versions as deploy/agent/install.sh.
uv venv -q --clear --python 3.12 "$dir/venv"
VIRTUAL_ENV=$dir/venv uv pip install -q polars==2.2.0 polars-nanook==0.14.1 polars-nanook-ray==0.3.0 "pyiceberg[pyarrow]==0.12.0" "ray[default]==2.61.0"
(umask 077; printf %s "$NANOOK_CLIENT_ID" >"$dir/client-id"; printf %s "$NANOOK_CLIENT_SECRET" >"$dir/client-secret")
"$dir/venv/bin/ray" get-auth-token --generate >/dev/null
"$dir/venv/bin/ray" start --head --num-cpus=4 --include-dashboard=false >/dev/null
cat <<EOF >>"${GITHUB_ENV:-/dev/stdout}"
LOAMZ_NANOOK_PROVIDER=ray
LOAMZ_NANOOK_PYTHON=$dir/venv/bin/python
LOAMZ_NANOOK_WORKSPACE=${NANOOK_WORKSPACE:-loamz}
LOAMZ_NANOOK_CLIENT_ID_FILE=$dir/client-id
LOAMZ_NANOOK_CLIENT_SECRET_FILE=$dir/client-secret
LOAMZ_NANOOK_WORKERS=1
LOAMZ_NANOOK_CPUS=1
LOAMZ_NANOOK_MEMORY_GB=2
EOF
