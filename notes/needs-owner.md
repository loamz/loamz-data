# Needs your decision (2026-11-29)

## Answered
MFA is on the Loamz account sign-in (all password sign-ins). Old schedules: remove (brief `tasks/cx-remove-schedules.md`). Superset's logo:
leave it. Push: done for `loamz-data` and `loamz-agents`. OpenAI is enough for now. Agent traces: on, working (experiment
`demo.etl.agent_traces`; `sp:loamz-agents` is now a member of the dev workspace with write access to that experiment only).

## Still open
1. **Let Agents reach workspace data?** `sp:loamz-agents` is a member now, but has no right to your pipelines or tables, so a workflow's
   pipeline step still answers "not found" until it is given access to what it should reach.
4. **Catalog tree: show empty groups again?** Hiding them removed the only place the tree showed the MLflow tracking address.

## Before the agent console becomes public (2026-11-29)
It is in `loamz-agents`, branch `task/agents-console` (worktree `../loamz-agents-console`), with its 37 commits from Loamz Chat; not merged,
not pushed. History scanned: no secrets, only the outlook address. Merging and pushing it publishes it. Chat does not frame it yet.
The framed console needs `VITE_AGENTS_CHAT_URL` in the Data console and the Agents web app served (`web/`, port 5174 in dev).

## Left on the dev workspace
The workflow "Example: greet, approve, record" (waiting in Approvals), the tag `prod` on `platform_health`, and the two `ag_*` pipelines
Antigravity made. The Agents server on port 8000 runs with the OpenAI key in its environment.
