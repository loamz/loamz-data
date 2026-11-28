# lead-serving-runner todo

- [x] 1. Lease and lifecycle: serve runs in their own task, heartbeat with `ready`, cancel, failed with log tail (agent.rs, serve/mod.rs)
- [x] 2. Model files: download, path and size checks, read-only mount, clean up (serve/files.rs)
- [x] 3. Serving rootfs: Dockerfile.serving, build.sh --serving, docs/ops/serving-image.md
- [x] 4. Model server and forwarder inside the sandbox (sandbox/loamz_serve.py, serve/link.rs)
- [x] 5. Relay loop (serve/relay.rs)
- [x] 6. Proof: unit tests, gVisor test passes here (tests/serving.rs)
- [ ] 7. Secrets named in the definition's env reach the lease (server lease_serve)
- [ ] 8. Whole path through a real server when the lead's files branch is on main
- [ ] 9. Docs, clippy, handoff
