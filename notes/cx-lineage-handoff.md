# HANDOFF: cx-lineage

- **Changed:**
  - `server/server/migrations/0103_cx_lineage.sql`: created `lineage_edges` table with unique constraint on `(workspace_id, src_id, dst_id, via_kind, via_id)` and indexes on `src_id`, `dst_id`, `via_id`.
  - `server/server/src/governance/lineage/`: created `mod.rs`, `model.rs`, `store.rs`, `service.rs`, `api.rs` implementing lineage recording on run completion, deduplication with count increment and timestamp update, drop/erase cleanup, and BFS graph traversal with depth cap (max 5) and node cap (max 200).
  - `server/server/src/compute/sql.rs`: extended `Analysis` with `pub target: Option<Relation>`, allowing CTAS (`Statement::CreateTable`) and `Statement::Insert` to record target table while visiting source relations.
  - `server/server/src/compute/service.rs`: resolved `analysis.target` if present with `Privilege::Modify` authorization, attached `target_table` to run spec, and called `lineage::service::record` in transaction upon run completion.
  - `server/server/src/governance/catalogs/service.rs`: made `display_path` `pub async fn` for computing securable display paths in lineage graph.
  - `server/server/src/governance/lifecycle/service.rs`: hooked `lineage::service::forget_securable` into securable drop (`remove_subtree`) and person data erasure (`erase`).
  - `server/server/src/governance/mod.rs`: exported `pub mod lineage;`.
  - `server/server/src/lib.rs`: registered `.merge(governance::lineage::api::routes())`.
  - `specs/data/v1/openapi.yaml`: documented `GET /api/v1/workspaces/{ws}/securables/{id}/lineage` endpoint and parameters.
  - `server/server/tests/layering.rs`: placed `"lineage"` after `"catalogs"` in service layer order.
  - `server/server/tests/it/lineage.rs`: added comprehensive integration tests for statement edge recording, chain visibility cutoff (objects caller cannot browse dropped with edges), direction/depth filtering, jobs/imports/maintenance, pipeline step edges with deduplication, and drop cleanup.

- **WIRE:**
  - `server/server/src/governance/mod.rs`: `pub mod lineage;`
  - `server/server/src/lib.rs`: `.merge(governance::lineage::api::routes())`
  - `server/server/tests/layering.rs`: `"lineage"` added directly after `"catalogs"`
  - `specs/data/v1/openapi.yaml`: `/api/v1/workspaces/{ws}/securables/{id}/lineage` path and schema definitions
  - `server/server/tests/it/main.rs`: `mod lineage;`
  - `server/server/src/compute/service.rs`: `crate::governance::lineage::service::record(...)` in `complete`
  - `server/server/src/governance/lifecycle/service.rs`: `crate::governance::lineage::service::forget_securable(...)` in `remove_subtree` and `erase`

- **Decisions and why:**
  - Placed `lineage` under `governance/` after `catalogs` to follow architectural boundaries and avoid circular dependencies between `compute` and `governance`.
  - Decoupled `compute` from `governance::lineage` by passing a lightweight `RunRecordInfo` struct to `lineage::service::record`.
  - Used BFS for graph exploration with `iam::visible` and `iam::within_scope` checks at each step, pruning traversal through any non-browseable nodes to prevent leaking downstream or upstream structures.
  - Handled pipeline step deduplication by extracting `pipeline_id` from `pipeline_step_runs` (or spec) and setting `via = ("pipeline", pipeline_id)`, deduplicating multiple runs of the same pipeline to increment count and update last timestamp.

- **Known limitations:**
  - Column-level lineage is out of scope per proposal 0020 (table and volume level only).
  - Web console UI is out of scope.

- **Not tested:**
  - Postgres integration tests are marked `#[ignore = "needs LOAMZ_TEST_POSTGRES_URL"]` and run when PostgreSQL is configured. Portable SQL subset used in migration 0103.

- **Risks introduced:**
  - None identified. Lineage queries enforce strict 404/pruning semantics when nodes are inaccessible, matching IAM visibility rules across the platform.

- **Checks run and why:**
  - `cargo test -p loamz-data-server --test it -- lineage::`: passes all 6 tests (0.5s).
  - `cargo test -p loamz-data-server --test layering`: passes all 4 tests including `services_form_one_line_with_no_loop`.
  - `cargo test -p loamz-data-server --test it -- the_routes_and_the_spec_agree`: passes (route matches OpenAPI spec).
  - `cargo test -p loamz-data-server --lib compute::sql`: passes all 11 unit tests.
  - `cargo clippy -p loamz-data-server --tests`: 0 warnings.
  - `cargo fmt --all --check`: clean formatting.
  - `.githooks/pre-commit`: passed.
