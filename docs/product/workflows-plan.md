Owner of the plan: the lead. Approved by the owner 2026-11-28. Console work (W5) is done by the owner with Antigravity, live; nobody assigns it.

# Workflows: which engine, how they are built, deployed and scaled

## Context
The owner wants workflows next (Copilot Studio style: a trigger, then steps: agent, approval, branch, loop, tools), and asked whether Airflow is the best way
to run **agent** workflows, and how to deploy and scale them. The Agents plan (P0 to P7) continues in parallel; this plan adds the workflow layer.
The two Agents-side facts that matter: an agent-workflow step is seconds to minutes and often waits days for a person; and there will be many of them
started by events. That is a different shape from a nightly data pipeline.

## What is true today (read from code, not run)
**Airflow for Loamz** (`loamz-data/server/server/src/compute/pipelines/`, `deploy/airflow/`, `loamz-deploy/roles/airflow`)
- Airflow 3.4, **one host, LocalExecutor** (steps are subprocesses of the scheduler), no triggerer, no HA, one Airflow for all workspaces, isolation by the door's signed token.
- A pipeline is a closed JSON definition in the catalog; the Dag file is **structure only** (the safe design: nothing typed reaches the file). Steps: `sql`, `job`, `import`, `ingest`, `check`.
- Each step is a Loamz run, dispatched by `LoamzStep` as the pipeline's **owner (a person)**; the operator **blocks and polls** every 2 s for up to 4 h, so **every waiting step holds a worker slot**
  (Airflow default parallelism about 32 for the whole installation).
- Triggers: cron and manual only. Absent: approval, branching, loops, parameters, step results, versions/draft/publish, backfill, SLAs, event triggers, service-principal identity. Editor: a JSON textarea and a read-only graph.
- `loamz-deploy/roles/airflow` **has never run on a real server**; nothing has been load-tested; no scheduler latency or parse-time numbers exist.

**Loamz Agents runtime** (`loamz-agents/server/runtime/.../kernel/`)
- A real **durable execution engine**: event-sourced journal, leases with epoch fencing, suspend/resume at no cost while waiting (days), durable approvals, child runs with join and cancel cascade, effect idempotency,
  non-determinism detection on replay, tenant-fair leasing, 123 written invariants, OTel spans, per-run budgets.
- Missing for workflows: **flows are Python code only** (no definition as data); no per-step retry or identity; no queue-depth admission; no run-tree/journal API; product chat runs are not restart-resumable (agent built per message);
  automations have no firing lease and a flat 15-minute timeout; replay cost grows with journal length (no snapshots).

## The evaluation (criteria that matter for agent workflows)
| | Airflow (as deployed) | Agents runtime + a definition layer | Temporal (MIT) | Conductor / Kestra |
|---|---|---|---|---|
| Waits of days for a person | slot held unless deferrable (needs triggerer) | **free, built, tested** | free, proven | built-in (human task) |
| Thousands of short event-started runs | scheduler latency and slot limits: poor fit | designed for it (fair leases); **unmeasured** | proven at scale | JVM service, heavy |
| Per-step retry, timeout, identity | retries yes; identity no | retry whole run only: to build | per-activity: yes | yes |
| Data steps, cron, backfill, lineage | **best fit** | no | no | partial |
| Identity, budgets, gateway, tenancy, approvals as we need them | owner-only today | **already integrated** | would be integrated by us | by us |
| New system to run | already planned | **none** | yes (server, DB, workers) | yes (JVM, DB, queue) |
| Definition as data (for a canvas) | structure file + our JSON | to build (interpreter) | "DSL workflow" pattern, by us | native JSON/YAML |
| Licence | Apache | ours | MIT | Apache (verify before use) |
Rule check ("use open source first, never build the engine unless nothing fits"): we already have an engine (Agents' runtime) that matches Temporal's core semantics; adding Temporal would stack a second durable layer under a first. The honest risk
is maintaining our own engine, so the choice is **gated by a measurement** and the definition is **engine-neutral**, so the engine can be swapped (Temporal first, per the table) without touching the console or stored workflows.

## Decision
1. **Two engines, one canvas component, split by workload.**
   - **Data pipelines stay on Airflow** (batch data steps, cron, backfill, lineage). Make it cheap to scale: make `LoamzStep` **deferrable** with a **triggerer** (a waiting step then holds no slot; the real work runs on Loamz compute, so Airflow only orchestrates), caps and pools per workspace, then Celery/Kubernetes executors only if a load test says so.
   - **Agent workflows run on the Agents runtime**: a declarative workflow definition (JSON graph) executed by a durable **interpreter** built on the existing journal, `spawn/join`, approvals and timers.
2. **Bridge both ways over public APIs only** (Data never depends on Agents code): a workflow step `pipeline` starts a Data pipeline (Data trigger API, as the workflow's service principal) and waits for its finish event; a pipeline step `agent` becomes a queued task in Data that Agents **leases** (machines connect out, the server never calls them).
3. **The "Automation" built this session is a one-step workflow**; it keeps working and is replaced by the interpreter in W2, not duplicated.
4. **The gate (W0) decides the engine under the definition.** Proposed pass marks (tune with the owner): 1,000 workflows waiting on approval cost no worker slot; a workflow starts and runs its first step in under 1 s p95; one worker sustains 50 steps/s; `kill -9` of a worker mid-run resumes with no duplicated effect; a 10,000-events/hour fan-out loses none. If it fails, the same definition is run by Temporal.

## Workflow definition v1 (engine-neutral, stored with version, immutable once published)
`trigger` (manual, schedule, webhook, Data event, pipeline/workflow finished) + `params` (typed, defaults) + `steps[]` with `id`, `needs`, `run_if` (all_success, all_done, any_failed), `retry` (max, backoff), `timeout_s`, `run_as` (owner, or a named service principal), and a kind:
`agent` (agent id, prompt template), `tool` (MCP tool or Data function), `pipeline` (run a Data pipeline and wait), `approval` (approvers, timeout, what happens), `branch` (a small safe expression over step results and params, **never code**), `foreach` (over a list result, bounded),
`wait` (time or event), `notify`, `set` (variable). Step results are stored; templates read `params.x` and `steps.id.result`. Limits like pipelines (steps, edges, size). Draft, publish, history, diff, rollback; every change audited.

## Phases (one owner per item; build first, test once per batch)
**W0 Gate and spikes (lead).** S1 interpreter prototype (3 kinds, durable across `kill -9`) and the load test above; S2 deferrable `LoamzStep` with a triggerer (100 waiting steps on 4 slots); S3 reference check of Temporal only if S1 fails.
**W1 Definition and storage (lead, Agents repo).** Schema, validation API, `workflows` feature (tenancy by Data workspace, registry fields: owner, status, risk tier), versions and publish, per-step identity model, secrets by reference.
**W2 Engine (lead, then Codex).** The interpreter on the runtime: per-step retry/backoff/timeout/identity, `foreach` fan-out with `spawn/join`, approvals with an inbox API, cancel cascade, **resumable by any worker** (register a factory for the interpreter), journal chunking for long runs, budgets per workflow, run-tree and journal APIs.
**W3 Triggers and events (lead on Data, Codex on Agents).** Durable per-subscription cursors on Data's event feed (exists), webhooks (exists, move to workflows), schedules, pipeline-finished; firing leases (the gap in automations), dedupe, loop protection, backpressure (queue-depth admission), per-workspace concurrency.
**W4 Data bridge (lead).** `pipeline` step; Data `agent` step by lease (a new run kind `agent` plus a lease route for service principals); pipelines get parameters, step results, versions and event triggers on the Airflow side.
**W5 Console (the owner with Antigravity, page by page, after backend contracts exist).** One canvas component (React Flow, MIT) with Start-trigger node, Add palette, inspector, undo/redo, Draft/Publish, Build/Activity/Monitor, as-code (JSON) view, run overlay, approvals inbox, templates. It edits both Pipelines (existing JSON) and Workflows. Antigravity is already in a live UI session: the lead does not assign this.
**W6 Deploy and scale (lead, Codex).** Agents worker units in `loamz-deploy` (roles gateway/runtime/jobs; N workers share Postgres, Redis for the bus), Airflow with triggerer, caps and pools, load-test scripts with the targets above checked in CI nightly, upgrade drill for journals across versions (`replays_from`), backup/restore, runbooks, hostile review (lease route, webhook, approval, branch expressions).

## Deploy and scale path (stated, not assumed)
Today everything is a single host under systemd and the Airflow role has never run on a real server; beta needs one host. **Stage 1** one host, several worker processes. **Stage 2** several hosts: managed Postgres and Redis,
N Agents workers, Airflow with Celery workers if the load test requires it. **Stage 3** Kubernetes. Each stage is gated by the load tests in W6, not by guesswork.

## Verification (end to end, once per batch)
`scripts/workflows-smoke.py` on its own servers: ana publishes a workflow (event trigger, agent step, approval, pipeline step); a file arrives; the run starts under the workflow's principal; it waits for approval with no slot held; bob approves as an approver; the pipeline runs; the result shows in one trace; `kill -9` of the worker mid-run resumes without a duplicate effect;
a stranger gets 404 on everything. Load tests against the W0 targets. `scripts/full-check.sh --quick` after `git merge main`; browser step for create, publish, approve.

## Where it lives in the console (owner's question, 2026-11-28)
Primary sidebar, AGENTS group: **Agents, Workflows, Knowledge** (a Tools item may join later). Creation (Describe it, From template, Blank) is on each page. The **second sidebar is for the inside of one object**: an agent (Build, Preview, Evaluate, Monitor, Access) or a workflow (Build canvas, Activity, Monitor, Triggers, Access); it is not a global Agents menu. `Pipelines` stays under Data engineering for Airflow data DAGs; agent workflows are `Workflows`, and the two meet through a `pipeline` step.

## Needs the owner
Agree the W0 targets and the gate; confirm the split (Airflow for data, Agents runtime for agent workflows, canvas shared); confirm licences before any new engine is adopted (Temporal MIT as reported; Conductor/Kestra Apache unverified); a real server to run both once (`loamz-deploy` is still uncommitted); the model provider key for the end-to-end run.
