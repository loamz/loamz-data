# Workflows W0: the gate and the spikes (2026-11-28)

## Decision
**The Agents runtime carries agent workflows; no new engine is adopted. Temporal is not needed now.** The gate (`loamz-agents/scripts/workflow_gate.py`) passes on Postgres and on four of five marks on SQLite.

| Mark | Target | SQLite (dev) | Postgres (production) |
|---|---|---|---|
| 200 workflows waiting for approval hold no worker slot | 0 slots | 0 slots, +5 MB | (same engine) |
| All of them finish when approved | all | 200 of 200, 3.3 s | n/a |
| p95 start to answer, 20 at once (3 steps, one agent step) | under 1.0 s | **1.16 s (misses)** | **0.50 s** |
| Steps per second, one worker | 50 | 66.6 | 156.3 |
| `kill -9` of the worker mid-step | resumes, answers once | resumes in 3.2 s | n/a |

Numbers are one laptop, one worker process, a stub step executor (no model calls): they measure the engine, not the models. Run it again on the real machine.

## What the gate found (and why it matters for the product)
- **An actor address is a mailbox.** My first gate sent every workflow to the same address and the throughput collapsed (50 workflows: 1 done in 60 s). Each workflow run and each agent-step execution needs **its own address**
  (`workflow/<run id>`, and `wfstep/…` made by `spawn_child`), built on demand by a registered factory (`register_factory`). This is also what makes a run resumable by any worker. The product wiring must do the same.
- A child run is re-run by the engine up to three times when it crashes. A step's own `retry` is now the only retry (`RunContext.spawn(..., retry_policy=)`).

## Built
`loamz-agents` branch `task/workflows`: `kernel/agents/{workflow_def,workflow_expr,workflow}.py` (an engine-neutral definition, a safe expression language that is data and never code, the durable interpreter with branch, approval, wait, set, agent steps with per-step retry and `run_if`), 20 tests, the gate script.
`loamz-data`: `LoamzStep` is **deferrable** with a triggerer (dev and the deploy role start one); `scripts/airflow-deferral-spike.sh`.

## Airflow spike (S2)
100 independent steps on 4 task slots, the fake Data server answering after 25 s: all 100 succeeded, at most 3 tasks ran at once, **56 waited at the same time** (tasks start about two a second, so 100 at once needs a longer wait). Waiting steps hold no slot.
Not yet measured: scheduler latency and parse time with thousands of Dags; the real Data server in the loop; the deploy role on a real host.

## Not done (next, in order)
W1 definition storage and versions in the Agents server; the product executor for `agent` steps (a chat run as the step's principal); approvals inbox and who may decide; `tool`, `pipeline`, `foreach`, `notify` steps; triggers on top; the console canvas (the owner with Antigravity).
