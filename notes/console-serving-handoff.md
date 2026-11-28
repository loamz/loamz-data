# HANDOFF: console-serving

- **Changed:** `web/src/screens/serving/` is a real screen: `ServingList`, `ServingDetail` (Overview, Try it, Logs, Access), `EndpointDialog` (create and edit), `TryIt`, `Logs`, pure `definition.ts` and `example.ts`. `web/src/api.ts`: `ServingEndpoint` now carries `definition` and `parent_id`; new `updateServing`; `servingInvoke` returns the status, time and body as they came (the model server's own non-2xx answers are not turned into a generic error). `WorkspaceShell` passes `me`. Removed `web/e2e/serving-preview.mjs`, `sample.ts` and its test. Docs: `docs-site/docs/console/serving.md` and its nav entry.
- **Decisions and why:** Start, Stop, Edit and Drop show for the endpoint's owner and workspace admins; the API has no "what may I do here" call, so a contributor who holds MODIFY by a grant does not see the buttons (the server would accept them). Logs say only the owner can read them (the server answers 404 to others). Compute choices list machines only (a serverless warehouse cannot serve). Version or alias is typed, not listed: no registered model existed to test a version picker against. The form has `noValidate` so the server's own refusal text is shown, not the browser's.
- **Known limitations:** The server's detail has no `signature`, so the Try it example is `{}` today; it is built from a signature as soon as the detail carries one. The server reports no resolved version for an alias, so the page shows what is saved (`@champion`), not what it resolved to.
- **Not tested:** (1) Any real model: the dev stack has no registered model (search `kind=model` is empty in Main and Personal), and I did not register one. So I never saw a real "starting" that a runner then moves on, a real "ready", a real answer from a model, or a real Stop of a running endpoint. (2) Bob's refusal: I was only cleared to sign in as ana, so I did not act as bob; the 404-for-people-without-MODIFY path is the server's and is covered by its own tests, not checked here. (3) Secrets in the environment list: the workspace has none. (4) The e2e: none for this screen, by the brief.
- **Risks introduced:** none new on the server. In the dev database a test endpoint `nyc.main.fare_endpoint` was created and then dropped through the console (a durable drop task).
- **Checks run and why:** `pnpm exec tsc --noEmit` (exit 0) and `pnpm test` (11 files, 135 tests passed; 6 are the new definition and example tests). `grep -rn -i "preview\|sample\|mock" web/src/screens/serving` finds nothing. A Vite server for this worktree on port 5181 against the API on 8020 (stopped afterwards; 5180 untouched), as ana, driven by Playwright.

## What each action did on the running API (as ana, workspace Main)

| Action | Result |
|---|---|
| Open Serving, no endpoints | "No endpoints yet" with Create endpoint |
| Create dialog | Schemas (`workspace.files`, `nyc.main`) and compute (`this-machine`) load. The model picker is empty and says "No registered model is visible to you in this workspace yet." |
| Create with a model name | Not possible from the real picker. To exercise the POST I answered the `kind=model` search in the browser with one fake entry (`nyc.main.nomodel`, test harness only); the create call itself was real |
| Create, version `0` | Refused, shown in the dialog: "choose exactly one positive model version or model alias" |
| Create, version `1` | Created, opened its page, state Stopped, toast "Created fare_endpoint" |
| List | One row: Stopped, name, `nyc.main.nomodel v1`, compute, requests, errors, p95, last request |
| Start | Toast "Could not start it" with the server's word "not found" (the model does not exist); state stays Stopped |
| Try it while stopped | Shows "wakes it, up to 60 seconds"; Send returned `503` "the model server is unavailable" in 0.3 to 3 s; counted in the 24 h numbers (2 requests, 2 errors) |
| Try it with `[1]` | Refused in the page before sending: must be a JSON object |
| Logs | "Nothing reported yet." with the not-live note |
| Access | The AccessList loads (Bob shown as reaching it from above) |
| Edit (stopped), idle minutes `0` | Server refusal in the dialog: "invalid endpoint idle time or minimum instances" |
| Edit, memory 2 GB, idle 20, compute this-machine | Saved; Overview shows the new values |
| Starting state | Not real: I rewrote the detail answer to `starting` inside the browser to check the layout (spinner, "Waiting for a runner…", Stop button; light, dark, 375 px phone, no horizontal overflow). The poll every 5 s while starting was not watched |
| Drop | Existing confirm, then back to the list, "No endpoints yet" |
| Bob | Not done (see above) |
