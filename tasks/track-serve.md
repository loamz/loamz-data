# Track T-SERVE: Online serving and the feature store

Start with one line: `Do tasks/track-serve.md.` You are the developer of this whole area: server, console, doors and runner pieces it needs, SDK, deploy, docs. Standing rules: `tasks/README.md`, `docs/process/parallel-work.md`, `docs/process/integrating-a-tool.md`, `docs/product/tracks.md`.

## Reference implementations (read before you write)
Read `docs/process/reference-implementations.md`: it says which file to copy for each step. For this track: Workspace editor section (a per-person process, `EditorHost`, idle sweep, token) and the runner's `door.rs`; Pipelines section for the `endpoint`/`feature_view` kinds and `dispatch`.

## Mission
A registered model becomes a callable endpoint with grants and scale to zero; features are defined once and served for training and inference.

## Contracts (final; change them by committing to the proposal first)
0017 (serving and features)

## You own
server `compute/serving/`, `compute/features/`, the runner's `serve` run kind and relay loop (`server/runner/src/serve.rs`, new), kinds `endpoint` and `feature_view` in `catalogs/model.rs` and `kernel/authz.rs`; console `screens/serving/`, `screens/features/`, `components/serving/`; SDK `loamz.features`; deploy changes for the online store setting.

## Work items, in order
Each item that names a brief (`tasks/<name>.md`) is that brief; do not wait for another track, build to the contract with fakes and mocks.
1. `cx-serving` server half (kind, state machine, relay queue and agent routes) together with the runner half (`serve` run kind, relay loop, local model server in gVisor): the whole path works with `mlflow models serve` on a dev compute. The lead reviews runner changes before merge.
2. `ag-serving-features-pages` (Serving part), then a browser step that serves a tiny model and calls it.
3. `cx-features` (feature views, materialize, online and historical), then the Features part of the pages.
4. Usage rows into the gateway usage view's shape so cost and usage pages can show serving beside models.

Antigravity takes the console half (`ag-serving-features-pages`) once the first item works end to end, so the track runs in two sessions.

## Interfaces
- You need: `T-DATA` for lineage edges (feature view to endpoint); `T-AI` for LLM endpoints that should appear beside served models.
- You give: The relay protocol to `T-DATA` (kernels reuse it).

## Working rhythm
One worktree and branch per work item (`task/<name>`), keep `notes/<name>-todo.md`, hand-off `notes/<name>-handoff.md` at the end of each item. Security-sensitive items are marked: ask the lead to review before merge, do not wait idle (start the next item).
When your branch is ready the lead integrates it with `scripts/integrate.sh task/<name>`.

## Track done when
Every work item is integrated, the track's browser step is in `web/e2e/workflow.spec.mjs`, its docs-site page and platform-map row say "built", and a short `notes/track-serve-report.md` lists what is not done and why.
