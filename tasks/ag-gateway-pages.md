# Playground and AI Gateway pages (branch task/ag-gateway-pages)

Track: **T-AI** (work item; suggested hands: Antigravity). Standing rules: `tasks/README.md` and `docs/process/parallel-work.md` (build mode: working feature and focused tests; depth of testing is a later hardening wave).

Reference code to copy from: `docs/process/reference-implementations.md` (pipelines, MLflow, editor: it names the file for each step).

## Goal
People chat with the models they may use, and workspace admins manage endpoints, keys, access, usage and budgets, in our own pages (not MLflow's).

## Read first
`docs/proposals/0015-ai-gateway.md` (the Contract section is final), `web/src/screens/ai/KindList.tsx` and `MlflowView.tsx` (existing AI screens), `docs/design` none.

## You own
`web/src/screens/gateway/`, `web/src/components/gateway/`, `web/src/mocks/gateway.ts`. Sidebar AI/ML gets **Playground** and **AI Gateway** (the latter only for workspace admins; members see Playground and their own Usage).

## Rules for this kind of task
Console only. Use the design system (`web/src/design/`, never edit it; rules in `web/src/design/DESIGN.md`): orange = action, violet = selected, icons one size, calm screens.
Every screen has a loading, empty, error and "you can't see this" (404) state, works in light and dark and at phone width. Names, never ids. Build against the shapes in the proposal with a
small mock layer (`web/src/mocks/<area>.ts`, switched on by `?mock=1`) so you do not wait for the server; switch to the real routes when they answer.
Add your sidebar item, route and api functions near the end of `WorkspaceShell.tsx`, `route.ts`, `api.ts`; add a step to `web/e2e/workflow.spec.mjs` when the server side is live.

## Deliverables (one `- [ ]` each in `notes/ag-gateway-pages-todo.md`)
1. Playground: endpoint picker from `GET /v1/models`, a chat thread with streaming (`stream:true`, server-sent chunks), system prompt, temperature and max tokens, per-answer tokens and cost and latency, copy, regenerate, a clear-thread action, "view trace" link, **compare** mode (the same prompt to two endpoints side by side), a **tools** drawer listing the caller's functions (EXECUTE) that the model may call (OpenAI tool-calling shape; a tool call runs `POST /functions/{id}/call` and is shown inline), a small "how to call this from code" snippet (Python with the OpenAI client pointed at the gateway).
2. AI Gateway page, tabs **Endpoints** (table, create dialog with provider, model, key, weight and fallback; delete), **Keys** (write-only value, never shown, `last_used`), **Access** (per endpoint: people and groups with Use; uses `PrincipalField`), **Usage** (by person, endpoint and day, date range, a stacked bar chart, totals), **Budgets** (table, create with scope workspace/person/endpoint, amount, period, action; shows spent and reset time; a bar for how much is used), **Traces** (recent calls with person, endpoint, tokens, cost, latency, link to the MLflow trace in the frame).
3. Over-budget (429) and not-allowed states are explained in plain words in the Playground; a banner when a budget is above 80 %.
4. Mock layer for every route in the contract until the lead's `ai/gateway` and Codex's usage routes are integrated.

## Out of scope
The framed MLflow pages (unchanged), any server code, model hosting.

## Done when
The e2e step (once the server is live) creates a key and endpoint against a local fake provider, chats, and sees usage rise.
- `notes/ag-gateway-pages-handoff.md` from `tasks/HANDOFF.template.md`, including a `WIRE:` list of the shared-file lines you added.
