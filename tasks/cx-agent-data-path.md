# Agent data path: answer questions on big data while moving almost none of it (Codex, branch task/agent-data-path)

This brief is **design-open**: the "do not ask design questions" rule does not apply to phase 1. Think first, then build.

## The problem
An agent that analyses warehouse data usually downloads rows into its sandbox, holds a credential the model can print, and moves every intermediate result out and back. Loamz owns both ends (Agents and Data), so it can do better than any client wrapped around somebody else's warehouse: **compute where the data is, move answers, not rows.**

Judge every choice by two numbers per question: **bytes the agent and model receive**, and **bytes read from storage**.

## Read first
`loamz-agents/docs/design/agent-data-path.md` (levels of data movement, ten ideas, six slices). It was written before Agents moved to Rust and Data moved to Polars Nanook, so treat everything it calls "built" as unverified.

Where to look today (seen on `main`, 2026-12-12; check before relying on it):
- Agents: the `describe_table` and `query` tools (`rs/crates/server/src/platform/data/tools.rs`), the code sandbox (`rs/crates/sandbox`).
- Data: statements on Nanook (`server/runner/src/nanook/`), the storage broker (`server/runner/src/broker.rs`), results as Arrow (`docs/proposals/0006-large-results.md`), Flight (`server/server/src/bi/flight.rs`).

## Fixed
- No credential reaches the sandbox or the model.
- Grants, row filters and column masks hold on every path, including anything cached or saved.
- Polars stays the engine: use it, do not work around it.
- Rust; dependencies official or popular only; no stand-ins.

## Yours to decide
How the cheapest way to answer gets chosen (metadata, pushdown, a handle to a server-side result, a slice); what the model is told so it uses them; how intermediate results live and expire; which of the ten ideas to drop. A better idea than the document's is welcome.

## Phase 1: design, then stop
`notes/agent-data-path-design.md`, at most two pages:
1. What works today and what does not, each claim with the command or file that shows it.
2. A baseline: run 10 realistic questions on the NYC taxi table and record both numbers for each.
3. The design, what you drop and why, and the budget each of the 10 questions should meet.
4. The smallest first slice and how a test proves it.
Commit it and stop. The lead reviews before any product code.

## Phase 2: the first slice
Build it, with a test that fails when a question goes over its byte budget.
