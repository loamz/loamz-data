# The Serving page, against the real server (branch task/console-serving)

Read `tasks/README.md` first, and `AGENTS.md` (no stand-ins). Console only (`web/`, `docs-site/`). Follow the 2-minute test rule in `CLAUDE.md`.
Worktree `../loamz-data-console-serving`. One screen, `web/src/screens/serving/`.

## Why
`Serving.tsx` is a 13-line "not available yet" because the first version ran on a mock, and the mock was removed. The server half is on main now
(`compute/serving/`, spec `/api/v1/workspaces/{ws}/serving…`, client in `api.ts` under "Serving and feature-store contract"). No model runs
yet (the lead is building the runner), so a started endpoint stays "starting" until a runner serves it: show that honestly, never fake it.

## Do
1. **List** (`api.servingList`): name (path), model and version, state dot (stopped, starting, ready, failed), compute, requests and errors in the
   last 24 h, p95. Empty state: "No endpoints yet", with the button below. Filter by name. A viewer or analyst never sees this screen (`roles.ts`).
2. **Create:** a dialog, Databricks-style: pick the schema, a name, the registered model (a `search` of kind `model`), a version or an alias (one of
   the two), compute (any, or one by name), memory, CPU, idle minutes, minimum instances (0 or 1), and up to 8 environment entries that each name a
   workspace secret (`LOAMZ_SECRET_<NAME>`, from `api` secrets list; never a value). Send `POST /securables` with `kind: "endpoint"` and the
   `definition` (`ServingDefinition`). Show the server's refusal text as it comes.
3. **Detail** (`api.servingGet`, refresh every 5 s while starting): the state and its error, the model and version it resolved, last request, the
   24 h numbers; Start and Stop (`servingPower`, needs MODIFY; hide the buttons from those who lack it, as other screens do); an Access tab
   (`AccessList`, privileges EXECUTE, MODIFY, MANAGE); a Logs tab (`servingLogs`, the saved stdout tail, with a note that it shows what the agent
   has reported, not a live stream); an Edit button on a stopped endpoint (`PUT` the definition).
4. **Try it:** a JSON box (`dataframe_split`, `dataframe_records` or `inputs`; start with an example built from the model's signature when
   `signature` is in the detail, else a blank object), Send (`servingInvoke`), the answer, status and time. A stopped endpoint says "this wakes the
   endpoint, up to 60 s" before it sends; show 503 "starting" and 504 as the server words them.
5. **Delete** an endpoint (the Catalog's drop path, with the existing confirm).
6. **Docs:** `docs-site/docs/console/` gets a Serving page; the sidebar entry stays under AI/ML.
7. Remove `web/e2e/serving-preview.mjs` if it still drives a mock; the browser test for this screen comes with the runner.

## Done means
`pnpm exec tsc --noEmit` and `pnpm test` pass, with a unit test only for what is logic (building the definition, the example from a signature).
`git grep -n "preview\|sample" web/src/screens/serving` shows no mock data. On the running site (port 5180, do not start or stop it), as ana: create an
endpoint on a registered model (make one with `scripts/dev-sample.py` data if present, else say you could not), see it in the list as stopped,
open it, press Start and see "starting", Stop it, and see a refusal as bob. Put a table of each action and its result in
`notes/console-serving-handoff.md` with anything you could not check. Commit on your branch; do not merge.
