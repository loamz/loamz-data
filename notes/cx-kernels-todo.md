# cx-kernels todo

- [x] Add migration `server/server/migrations/0302_kernels.sql` for the kernels table
- [x] Implement `server/server/src/compute/kernels/` (`model.rs`, `store.rs`, `service.rs`, `api.rs`, `mod.rs`)
- [x] Implement runner support in `server/runner/src/kernel.rs` and wire into runner (`lib.rs`, `work.rs`, `agent.rs`)
- [x] Wire kernel routes into server (`compute/mod.rs`, `lib.rs`) and update `tests/layering.rs`
- [x] Update OpenAPI spec in `specs/data/v1/openapi.yaml` and verify route agreement
- [x] Add integration tests in `server/server/tests/it/kernels.rs` covering start, list, delete, idle timeout, and permission check
- [x] Run `cargo clippy` and `cargo test` on the worktree
- [x] Complete `notes/cx-kernels-handoff.md` and commit changes
