# Parallel work: how several agents build at once without colliding

This is **build mode**: each agent delivers a working feature against a written contract; depth of testing is a later hardening wave (the lead's), not
a gate on every branch. Each task still ships its focused tests and a hand-off, but nobody waits on `full-check` to keep going.

## What makes parallel work safe

1. **Contract first.** Every feature has its API (paths, JSON shapes, errors), its definition schema and its screens written in a proposal before any lane starts.
   Console work builds against the shapes with mocks until the server lands; server work builds to the shapes without waiting for screens.
2. **Directory ownership.** One owner per directory in a wave (listed in each brief). New server code goes in a **new module directory** of its own
   (`server/server/src/<area>/<feature>/`), new screens in `web/src/screens/<area>/`, so branches add files rather than edit shared ones.
3. **The shared files** are edited in small, mechanical ways and any conflict is resolved by the lead at integration:
   - `server/server/src/lib.rs`: one `.merge(<feature>::api::routes())` line.
   - `kernel/settings.rs` and `kernel/state.rs`: a feature reads its own settings with a helper in its module (`std::env::var("LOAMZ_DATA_<FEATURE>_...")`); no edit unless the brief says so.
   - **Migrations:** one new file per task, `server/server/migrations/01NN_<task>.sql` (use the number in the brief; the lead squashes them into the first migration before release). No edits to `0001_init.sql`.
   - `specs/data/v1/openapi.yaml`: append paths at the end of the file under a comment naming the task; the spec test must agree with the router.
   - `web/src/WorkspaceShell.tsx`, `route.ts`, `api.ts`: add your lines near the end of each list; do not reorder or reformat.
4. **Never touch** another lane's files: `ai/mlflow/` and `compute/pipelines/door.rs` and `governance/workspaces/ui_session.rs` are the lead's; `web/src/design/` is nobody's (copied from loamz-chat).
5. **Work as the person.** Anything a feature does for a caller uses `WsCtx`, `iam::require`/`iam::may` and the person's rights now; nothing authorizes from the environment. A caller who may not see a thing gets 404.
6. **Open source first.** If a task needs an engine, it uses the open-source one named in its proposal; it writes the seam, not the engine.

## Tracks and lanes

Work is organised in **tracks**: one developer owns one feature area end to end ([tracks.md](../product/tracks.md)). Within a track the lanes below are only skills; the same developer may do them all.

## Lanes

| Lane | Does | Does not |
|---|---|---|
| **Lead** | proposals and contracts, spikes, identity plug-ins, doors, security, runner and sandbox changes, settings and wiring, integration, deploy roles | long console builds |
| **Antigravity** | all console code: screens, flows, empty and error states, light and dark, phone width, the console side of each contract; SDK and CLI surfaces when a brief says so | server code, doors, migrations |
| **Codex** | self-contained backend modules from a checklist: tables, services, routes, jobs, adapters, with focused tests | doors, identity, runner internals, console |
| **Copilot** | reviews (security and correctness), test gaps, docs checks, flaky hunts | features |

## Each task, in order

`git worktree add ../loamz-data-<name> -b task/<name> main` · `git merge main` · read the proposal and brief · keep `notes/<name>-todo.md` · commit small ·
when the todo is all checked, `notes/<name>-handoff.md` and stop. The lead integrates branch by branch with `scripts/integrate.sh task/<name>`.

## Order of waves

Wave A (now): pipelines API and pages, gateway usage and pages, lineage, alerts and checks, jobs pages, the doors review. Wave B: serving, knowledge bases, feature store,
Agents page. Wave C: BI, ingestion with egress, notebooks. Wave D: apps, discovery and cost, Git deploy. The table with every task, lane and dependency is in
[platform-map.md](../product/platform-map.md#execution-plan).
