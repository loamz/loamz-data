# Polars is the only engine: console and docs (branch task/ag-polars-only)

Base: `git worktree add ../loamz-data-ag-polars-only -b task/ag-polars-only task/data-no-modal` (not `main`: Modal is already removed there).
Hand: Antigravity. The standing rules are in `tasks/README.md`.

## Goal
Everything a person reads in the console and the docs says Loamz Data has one engine, Polars (`pl.sql`, run on Polars Nanook), and shows
Polars as the way to use a table elsewhere. Nothing tells them to use DuckDB.

## Contract (final, do not redesign)
- Owner decision, 2026-12-06: Polars only; DuckDB is removed. Iceberg stays the table format. Compute runs on Polars Nanook: a local Ray
  cluster, Kubernetes, the customer's AWS, or Nanook serverless (serverless reaches only AWS S3, so tables in R2 use the other three).
- **The look does not change.** Same components, sizes, spacing and colours; only words and code snippets change. Take before/after
  screenshots (light and dark) of a table page's "Use it elsewhere" popover and the New table dialog into `notes/ag-polars-only/`.
- The connection snippet (proven against the dev stack):

```python
import polars as pl
from pyiceberg.catalog import load_catalog
from polars.io.iceberg import IcebergCatalogConfig

cat = load_catalog("loamz", type="rest", uri="<server>/api/v1/workspaces/<workspace-id>/iceberg",
                   warehouse="<catalog>", token="<token>")
df = pl.scan_iceberg("<schema>.<table>", catalog=IcebergCatalogConfig.from_catalog(cat)).collect()
```

## Others are doing (do not edit)
`task/data-nanook` (runner, statement path, build tooling), `task/data-polars-jobs` (jobs, sandbox image, seed scripts),
`task/cx-polars-only` (server functions, table catalog, SDK, some scripts). `CLAUDE.md` is the lead's.

## You own these paths
- `web/src/components/TableTab.tsx` ("DuckDB connection" becomes "Polars connection" with the snippet above, filled in as the DuckDB one is),
  `web/src/components/NewDialog.tsx` (the line naming DuckDB), `web/src/units.test.ts` (sample strings that show a DuckDB script or a
  DuckDB traceback become Polars ones; the tests still test the same thing).
- `docs-site/`: `connect/duckdb.md` becomes `connect/polars.md` (the snippet, SQL with `pl.sql`/`SQLContext`, and a short "Run it on Nanook"
  section with `.remote(ctx)`), the nav in `mkdocs.yml`, and every page that names DuckDB as the engine.
- `docs/` and `README.md`: current-state text says Polars. Proposals and decision logs keep their history: add a one-line
  "Update, 6 Dec 2026: DuckDB replaced by Polars" at the top where they describe the engine; do not rewrite them.

## Deliverables (one `- [ ]` each in `notes/ag-polars-only-todo.md`)
1. Table page popover and New table dialog, with screenshots that show only the words and snippet changed.
2. `units.test.ts` samples.
3. `docs-site/docs/connect/polars.md` and the nav; the DuckDB page removed.
4. Every other DuckDB mention in `docs-site/`, `docs/`, `README.md`, handled as above.
5. `grep -rniE 'duckdb' web/src docs-site docs README.md` lists only history lines, each named in the handoff.

## Out of scope
Server code, the SDK, scripts, CI, `CLAUDE.md`.

## Done when
- `cd web && pnpm test && pnpm build` pass; `mkdocs build --strict` passes for `docs-site` (in the tools venv) if it builds today.
- `notes/ag-polars-only-handoff.md` from `tasks/HANDOFF.template.md`.
