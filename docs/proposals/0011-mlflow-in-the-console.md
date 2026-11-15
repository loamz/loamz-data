# 0011: MLflow in the console, framed where it is deep, ours where it is governance

Status: proposed 15 Nov. Owner: the lead. Builds on 0008 (AI phase) and 0010 (the editor door).

## Decision

Use MLflow's own UI for the deep, fast-moving screens, and write our own pages only for what MLflow cannot know.

| Framed (MLflow's UI) | Ours (console pages) |
|---|---|
| trace viewer and span detail, evaluation results, run comparison, model and prompt version detail | lists of experiments, models, prompts and functions (names, not ids; only what the person may see), first-run and empty states, links across the platform (run to job to code file to compute), functions as agent tools, Loamz Agents, usage and cost, who can see what |

Why: it is Apache-2.0 and ships GenAI features every few weeks; rebuilding trace trees and eval tables is weeks of work and then a chase forever. This is the same shape as the editor: the engine is theirs, the door (sign-in, authorization, audit) is ours.

## What is different from the editor

The editor is one container per person behind a door. MLflow is one shared server for every workspace, and its UI talks to its API. So **the framing is only safe if every call the UI makes goes through our gateway**, which is deny-by-default (`server/server/src/ai/mlflow/model.rs`). The UI becomes one more client of the gateway.

## Shape

- The UI is served on the workspace's own site at `/mlflow/` (like `/ide/`), so the workspace is known from the host.
- A cookie `loamz_ml` (HttpOnly, Secure, SameSite=Strict, path `/mlflow/`) is set by `POST /api/v1/workspaces/{ws}/mlflow/session`, as the editor's is. A Caddy `forward_auth` route checks it and turns it into the person's bearer token for the gateway.
- Static files (the UI's JavaScript and CSS) come straight from MLflow: they hold no data. `ajax-api/*` calls go to the Data server's gateway as the person, never to MLflow.
- MLflow runs with a fixed `--static-prefix /mlflow`.
- The gateway gains the UI's routes, each with the checks the REST routes already have: workspace scoping, 404 for what the person may not see, trace privacy. A route the UI uses that we cannot govern (likely `graphql`) answers 404 and we check the UI still works without it.
- The frame hides MLflow's own header and sidebar (a small patch of its served page in the door, kept tiny) and follows the console theme.

## Stages (each ends with `make quick` green and a browser step)

1. **Spike (1 to 2 days).** Run MLflow with `--static-prefix /mlflow` behind Caddy. Record every request the UI makes for: experiments list, a run page, run compare, a trace page, the model registry, a prompt, evaluation results. Write the list of routes and which the gateway already has. Say whether `graphql` is needed. Stop and report.
2. **Session and door.** The session route, the cookie, the auth route, the Caddy block, in `deploy/dev` and the e2e script. Another workspace's cookie finds nothing; no cookie is 401.
3. **Gateway routes for the UI.** Add each route from the spike, with tests on SQLite and Postgres: member sees own workspace only, outsider 404, trace privacy holds, unknown route 404.
4. **The frame.** A console screen that shows `/mlflow/…` for a given experiment, run, trace, model or prompt, without MLflow's own chrome, and the theme. "Open in MLflow" on our list and detail pages; our pages stay the entry.
5. **Docs and upgrade check.** `docs-site` page; pin the MLflow version; the browser test opens a framed run and a trace and checks another workspace's names never appear.

## Findings from stage 1 (details in 0011-spike-routes.md) and what they change

- The UI makes 22 distinct read calls. Only 9 are semantic equivalents of routes the gateway already has; the rest (`artifacts/list`, `get-trace-artifact`, `traces/metrics`, `issues/search`, `datasets/search`, `scorers/list`, `GET traces`, `GET experiments/search`) each need their own workspace check. That is the real work of stage 3.
- **GraphQL cannot be answered 404**: the run page and experiment page spin forever. It is read-only and the UI sends two operations. **Whitelist by the exact query text** (compare the normalized `query` to the two the UI sends, then check the `experimentId` or `runId` against the workspace), not by `operationName`: a body can carry any name over a different query.
- **The frame is read-only.** The spike saw reads only; the UI also has buttons that write (edit tags, delete a run, create a version). Every write route stays denied (404 for what is not seen, 403 for what is seen but not allowed) until it has its own privilege check. Writes keep going through the client and our pages.
- **Hiding MLflow's header and sidebar** is CSS on `<aside>`, with no query option. Stock Caddy has no response rewriting (`sub_filter` is nginx's), so the Data server serves the shell page itself (MLflow's `index.html` with the style added) and only static files go straight to MLflow.
- `/users/current`, `/ui-telemetry` and `/assistant/*` answer 404 and the UI is fine.

## Stage 2 built (15 Nov)

- `POST/DELETE /api/v1/workspaces/{ws}/mlflow-ui/session` sets and clears the cookie `loamz_ml` (path `/mlflow-ui/`), kept as a hash in `mlflow_ui_sessions`; it ends when the person is unassigned or erased. The prefix is `/mlflow-ui`, not `/mlflow`, because the console's own pages live under `/mlflow/…`.
- The Data server is the door (`ai/mlflow/door.rs`): `GET /mlflow-ui/` is MLflow's page with its header and sidebar hidden, `static-files/*` passes through, and every other path is 404 until stage 3. No Caddy block is needed.
- **MLflow must run with `--static-prefix /mlflow-ui`, and `LOAMZ_DATA_MLFLOW_URL` ends in `/mlflow-ui`.** With a prefix, MLflow's API moves below it too, so the gateway's upstream address carries it. Changed in `dev.sh`, `e2e-run.sh` and `compute-smoke.py`. **`loamz-deploy` (the production template) needs the same two changes, and the reverse proxy must send `/mlflow-ui/` to the Data server.**
- Checked against the real MLflow 3.18 UI on a throwaway stack: the page and its static files load through the door with the chrome hidden, and its API calls are 404.

## Stage 3 built (15 Nov)

- `ai/mlflow/ui.rs`: each call the page makes is turned into one of the gateway's own operations, so it gets the same checks and the same names. Only reads are allowed (a list of 16 operations); every write is 404. The page's `GET` searches become the gateway's search; a model-versions search that is not by one model's name answers an empty list.
- Not governed yet, so empty lists (they tell nobody anything): evaluation datasets, scorers, issues, trace metrics, the recent-traces widget. `/users/current`, `/ui-telemetry` and `/assistant/*` are 404 and the page is fine.
- **GraphQL** is answered only for the two queries the pages send, matched word for word (`graphql/*.graphql`, white space ignored), with exactly one id as the variable, checked against what the person may see. The workspace prefix is taken off every name and `artifactLocation`/`artifactUri` are blanked. A known name over another query, extra variables, another workspace's id, introspection: 404 and nothing reaches `MLflow`.
- Static files are kept in memory (up to 64 MiB) and asked for again once if `MLflow` drops one: a page asks for dozens at once and a single-worker `MLflow` dropped some.
- Checked in a real browser against the real UI with a seeded experiment, runs, a trace, a model and an artifact: the experiment, run, run comparison, artifacts, traces list, trace detail with spans, model registry and prompts pages all load with nothing failing but the three 404s above. Trace text shows our "[content not kept]" rule.

## Stage 4 built (15 Nov)

- `MlflowView` (`/mlflow-view/<where>`): opens the person's session, then frames `/mlflow-ui/#/<where>` full height under a slim "Back" bar. The console's address follows where you are in MLflow, so back, reload and a shared link return to the same place.
- "Open in MLflow" on our experiment page (runs or traces, as open) and on model and prompt pages. Our pages stay the entry; the lists keep names, not ids.
- Dev: the Vite proxy for `/mlflow-ui` sends `x-forwarded-host` (`xfwd`), without which the door cannot tell which workspace's site the browser used.
- Known: MLflow's "send your first trace" card shows a tracking address that is the console's, not the gateway's `/api/v1/workspaces/{ws}/mlflow`. MLflow's page is light-only, so a dark console shows a white frame.

## Stage 4 revised (15 Nov): as Databricks does it

Databricks opens an experiment straight into MLflow's own screens, with a sub-menu (Runs, Models, Traces) beside them. We did the same: the Experiments list opens `MlflowExperiment`, which resolves the catalog name to MLflow's experiment id and frames `experiments/<id>/runs`. MLflow's own sidebar holds the experiment's navigation, which the console hides, so the console draws the menu (Runs, Traces, Evaluation runs, Models, Overview: the parts that work here) and moves the frame with `location.hash`. Our own experiment page, its run files viewer and their code are deleted. Model and prompt pages stay ours for now because they edit prompt aliases (the frame is read-only), with "Open in MLflow" on them.

## Stage 4 final (15 Nov): MLflow's own sidebar is the second sidebar

The owner asked for MLflow's real sidebar beside the console's, not a menu of ours. So nothing of MLflow's page is hidden or changed: the door serves its page as it is (the style that hid the sidebar is gone, and so is the menu the console drew). MLflow's sidebar, with its GenAI / Model training switch, shows next to ours. The frame keeps the console's address in step by watching the frame's `pushState` (MLflow's router uses it, so there is no `hashchange`). Its sidebar's AI Gateway, Settings and Docs links lead to screens we do not govern yet and show errors or nothing.

## Survey of MLflow 3.18's UI (15 Nov), what it means

- **Theme** is read once into React state from `_mlflow_dark_mode_toggle_enabled`; no listener, no outside hook. The frame restarts when the console's theme changes.
- **No embed mode**: no query flag, no postMessage, no `window.parent`. The only server-side switches are in the `server-info` answer: `features_enabled.gateway` hides AI Gateway (we set it false in the door); nothing hides Settings, Docs or the GenAI / Model training switch, so those links are hidden by a style (`NOT_YET` in `door.rs`).
- The UI uses a hash router, relative API paths (so the page must load at `/mlflow-ui/` with the trailing slash) and fixed `X-Frame-Options: SAMEORIGIN` upstream.
- **Workspaces are native**: `--enable-workspaces`, header `X-MLFLOW-WORKSPACE`, a `workspace` column on experiments, datasets, registry and gateway tables, SQL stores only. A candidate to replace our name prefix (a separate spike, because it changes storage and every gateway route).
- **Cookies named `mlflow-request-header-<Name>` become request headers** on every UI fetch: a same-origin page can make the UI send headers. Another reason to give MLflow its own origin.
- **External hosts a locked-down deployment must know**: `cdn.jsdelivr.net` (the Monaco editor, in the gateway and judges screens, which we hide), `cdn.plot.ly` (a map chart default). Everything else is a link, not a fetch. MLflow also sends UI telemetry; the server's telemetry opt-out covers it.

## Not in scope

Rebuilding trace or evaluation screens; a second MLflow server per workspace; changing what the gateway allows for the REST client.

## Risks

- The UI uses routes we cannot govern: stop at stage 1 and decide per route (allow with a filter, or leave it out).
- The UI lists across experiments: the gateway must rewrite searches to this workspace's experiments, as it does for the client.
- Upgrades break the small page patch: pinned version, and the browser test is the alarm.
