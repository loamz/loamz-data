# MLflow artifact implementation notes

## Redirect spike

Run `scripts/heavy.sh env MLFLOW_DISABLE_AGENT_HINT=1 ~/.cache/loamz/mlflow-venv/bin/python bench/mlflow_artifact_redirect.py` with loopback networking. MLflow 3.18's `HttpArtifactRepository` follows a cross-origin 307 for PUT, preserves the file body, and drops the Loamz Authorization header; it follows GET and drops Authorization there too.

## Unresolved transfer contract

The existing `Store::sign_put` signs only the method and object key. It does not bind a size limit, enforce a per-run quota, or make the address single use. Once given the URL, a client can send an arbitrarily large file or reuse it without the gateway seeing the acceptance. A size check before issuing the URL does not enforce the limits at storage, especially for concurrent requests and overwrites. `Store::sign_get` likewise cannot set the required download response headers through its interface. Folder stores cannot issue signed URLs at all. Redirects therefore cannot safely meet the requested acceptance limits with the existing store API.

A bounded streaming gateway can count bytes and enforce per-file and per-run reservations, but the requested redirect rule says to use redirects when the client supports them. Alternatively, a storage-side upload broker or provider-enforced signed constraints with durable reservations and replay handling needs a separate supported contract. No artifact routes have been enabled while that choice is unresolved.

## Approved transfer decision

The lead approved bounded streaming for uploads with durable per-run reservations and recovery. Downloads stream too unless storage can guarantee all three required response headers. A temporary upload must not replace the visible object until complete; quotas and recovery need to work across processes and crashes.

The schema volume is a shared securable with its own grants, so direct volume routes and compute mounts must not become a bypass around experiment authorization. The gateway must isolate its internal files from ordinary volume access, including inherited grants and vended credentials, or fail closed.
