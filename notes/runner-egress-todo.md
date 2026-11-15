# Runner Egress Door Todo

- [ ] 1. Create `server/runner/src/egress.rs` with `EgressGrant`, `EgressDoors`, listener per connection, TCP bidirectional proxy.
- [ ] 2. Export `pub mod egress;` in `server/runner/src/lib.rs`.
- [ ] 3. Wire `EgressDoors` into `server/runner/src/work.rs` (open alongside Doors when `lease.egress` is present).
- [ ] 4. Unit and integration tests for egress proxy in `server/runner/tests/egress.rs` or `server/runner/src/egress.rs`.
- [ ] 5. Run `cargo clippy` and `cargo test` on runner workspace.
- [ ] 6. Write `notes/runner-egress-handoff.md` and stop for review (security-sensitive).
