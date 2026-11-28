# Use MLflow's Playground (branch task/lead-mlflow-playground)

Read `tasks/README.md`, `AGENTS.md`, `docs/proposals/0015-ai-gateway.md`, `docs/design/mlflow-contract.md`, then `server/server/src/ai/mlflow/{door,ui,model}.rs`
and `server/server/src/ai/gateway/{door,call,endpoints,budgets,usage}.rs`. Server and console. Test rule: 2 minutes; heavy commands only through
`scripts/heavy.sh` (never wrap scripts that take it themselves).

## Why
The owner decided: use MLflow's own Playground (open source first) instead of ours (`web/src/screens/gateway/Playground.tsx`). MLflow 3.18 has a
Playground tab per experiment (`/experiments/<id>/playground`: chat messages, load and save prompt versions) and a "Query endpoint" box on an
endpoint's page. Both call MLflow's gateway: `POST /gateway/mlflow/v1/chat/completions` (OpenAI shape, `model` = endpoint name) and list endpoints with
`GET ajax-api/3.0/mlflow/gateway/endpoints/list`. Our door (`ai/mlflow/ui.rs`) forwards only read-only operations, answers `features_enabled.gateway =
false` and hides the `#/gateway` and `/playground` links (`NOT_YET` in `door.rs`), so none of it works yet.

## The security point
Our access and budget checks live in our gateway door (`ai/gateway/door.rs`, `call.rs`: `usable`, `before_call`, usage rollup, traces under the person).
A call from MLflow's page must go **through those**, never straight to MLflow's own gateway. If it skips them, a person without access or over budget could call a model.

## Do
1. **Discover:** drive MLflow's Playground and Query box with Playwright as ana against your own server (fresh DB, free port; MLflow with
   `--artifacts-destination <dir> --serve-artifacts` as `scripts/lib-mlflow.sh` does; a tiny OpenAI-compatible provider in the test only, as
   `tests/it/common/fake_mlflow.rs` and the knowledge smoke do). Write down exactly which requests the page makes (list endpoints, invoke, prompt
   register/load, experiments tabs) and what shapes it expects.
2. **Adapter in the MLflow door:** answer the endpoint list from our `usable()` list translated into MLflow's shape (only endpoints the person may use);
   route `gateway/mlflow/v1/chat/completions` (and any other invoke path the UI uses) to our gateway door's call path as the person, so access, budgets,
   usage rows and traces apply; set `features_enabled.gateway` only as far as the page needs; keep MLflow's gateway **admin** (secrets, create endpoint,
   budgets) hidden: those stay in our AI Gateway page. Everything else stays deny-by-default; a caller without use of the endpoint gets 404.
3. **Unhide** the Playground link in the MLflow frame; handle the sidebar entry: our own "Playground" item opens MLflow's Playground in the frame (find the
   right place; if it needs an experiment, say how a person gets one), and **delete** our Playground page, its route, tests and docs (no back-compat).
4. **Proof (Playwright + API, as ana and bob):** a message from MLflow's Playground returns the provider's answer and appears in `gateway_calls` /
   the Usage tab under ana; after a budget is exhausted the next call is refused; bob without access sees no endpoint in the list and a 404 on invoke.
   Add focused Rust tests for the adapter (SQLite and Postgres), and a `scripts/mlflow-playground-smoke.py` with its output in the handoff.

## Done means
Focused tests, layering, clippy, `pnpm exec tsc --noEmit`, `pnpm test`, docs and spec updated, handoff `notes/lead-mlflow-playground-handoff.md` with what
you ran and could not. Short commit subjects, no trailers; do not push or merge; do not touch the dev stack (8020, 5180, 8097, 5100, 8095).
