# cx-lineage todo

- [x] 1. `lineage_edges` table (migration 0103) and `record(...)` called from run completion in one transaction with the final state: SQL runs (tables read and CTAS/INSERT target), jobs (`reads` and `table_writes`), imports (volume file to table), maintenance (none)
- [x] 2. Pipeline edges: pipeline steps contribute edges with `via` = the pipeline (record from run's spec and `pipeline_step_runs` hook)
- [x] 3. `GET /api/v1/workspaces/{ws}/securables/{id}/lineage?direction&depth` route with visibility rule (nodes caller may not BROWSE dropped with edges; depth capped at 5, 200 nodes)
- [x] 4. Drop and erase: edges of a dropped securable are removed with it (hook into `forget_securable` in lifecycle drop and erase)
- [x] 5. Tests: focused tests in `server/server/tests/it/lineage.rs` covering chain a to b to c visibility cutoff between two people, statement reading two tables and writing one recording both edges once, deduplication, jobs, imports, pipelines, drop and erase
- [x] 6. OpenAPI spec updated in `specs/data/v1/openapi.yaml`, `tests/layering.rs` updated, verification passes, and handoff document `notes/cx-lineage-handoff.md`
