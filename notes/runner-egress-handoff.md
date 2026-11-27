# HANDOFF: runner-egress

- **Changed:**
  - `server/runner/src/egress.rs`: Implemented `EgressGrant`, `EgressDoors` proxying Unix domain sockets (`/egress/<name>.sock` or `/inputs/egress/<name>.sock`) to external host:port endpoints with strict target binding, concurrency limiting (semaphore of 64), timeout handling, and unit test with local loopback TCP echo server.
  - `server/runner/src/lib.rs`: Registered `pub mod egress;`.
  - `server/runner/src/work.rs`: Added `pub egress: Vec<crate::egress::EgressGrant>` to `Lease`, started `EgressDoors` when `!lease.egress.is_empty()`, mounted `("egress", dir.join("egress"))` for sandboxes, enabled door permissions for the sandbox, and cleanly dropped doors on lease termination.

- **Security notes (for review):**
  - Sandboxes retain NO external network capabilities.
  - The proxy strictly connects to the exact host and port specified by the admin in the connection grant; no arbitrary network egress or host redirection is possible.
  - Sockets are bounded to private directories and closed/unlinked when the run completes.

- **Checks run:**
  - `cargo clippy -p loamz-runner --all-targets -- -D warnings`: Passed.
  - `cargo test -p loamz-runner`: 46 passed, 0 failed.
