# 0014: Airflow in the console, the way MLflow is

Status: built 15 Nov 2026 (the spike said **go**, below; what is built is at the end). Owner: the lead. Replaces the gateway-only design of [0009](0009-workflows.md) where they differ; the review
amendments of 0009 (data not code, authorize every dispatch, separate identities, durable cross-database operations, ceilings) all stay.

## What changed since 0009

- **Airflow is 3.4.0** (0009 pinned 3.1.1). Read from the installed package, not guessed: `~/.cache/loamz/airflow-venv`.
- **MLflow taught us** (0013) that an allow-list gateway over a big upstream API cannot keep up, and that the upstream's own enforcement plus
  our identity and grants is smaller and shows every feature. Airflow has the same seams:
  - **A pluggable auth manager** (`BaseAuthManager`): who the caller is (`get_user_from_token`), and one question per resource
    (`is_authorized_dag`, `_connection`, `_variable`, `_pool`, `_configuration`, `_view`, `_team`, plus batch and "which ids" variants).
    The UI and the REST API both ask it.
  - **Teams** (`[core] multi_team`, since 3.2): a Dag belongs to a team through its bundle, and the auth manager is told the team. A workspace is a team.
  - **Native YAML Dags** (3.4): a Dag is a `.yaml` file with a closed value grammar. Tasks are `uses: <operator import path>` or a stub.
    We never let a person write one: **the server writes them** from a pipeline definition, always `uses: LoamzStep`.

## Design

```mermaid
flowchart LR
  P["person<br/>console"] --> F["Airflow UI in a frame<br/>own origin a-&lt;id&gt;.base"]
  F --> D["Loamz door (Data server)<br/>cookie, ticket, signs a short JWT"]
  D --> A["Airflow 3.4 api-server<br/>LoamzAuthManager"]
  S["Data server<br/>pipeline = catalog object"] -->|"writes YAML Dag into the team's bundle"| B[("Dag bundle folder per workspace")]
  A -->|"scheduler runs LoamzStep"| L["Loamz Data API<br/>POST /runs, /sql/statements, /imports"]
```

1. **A pipeline is a catalog object** (`pipeline`, `catalog.schema.name`), as in 0009: grants, hiding, ownership, drop, erase. Its definition
   is a closed JSON document (steps, dependencies, retries, schedule), validated by the server. On save the server writes one `<dag_id>.yaml`
   in the workspace's bundle folder. `dag_id` is opaque and server-made. Steps are always `uses: loamz_airflow.LoamzStep` with a step id and
   nothing else a person chose reaches Airflow.
2. **Identity.** The door authenticates the person (the same ticket and own-origin cookie as MLflow, 0013) and mints the short Airflow JWT
   (about 10 minutes, renewed by the frame bridge). `LoamzAuthManager` only accepts tokens signed with the door's key. The JWT carries the
   person, their workspace (team), and the pipelines they may see, run or edit, computed from catalog grants when it is minted.
3. **Authorization is Airflow's own,** answered from the claims: Dags and runs and task instances of other teams or without a grant do not
   exist for them (filters on every list); trigger needs EXECUTE, edit and pause need MODIFY. **Connections, variables, pools, configuration,
   plugins, providers, users and roles are denied to everyone;** the menu items are hidden. Providers and Admin never show.
4. **Execution.** `LoamzStep` submits one Loamz call as the pipeline's owner, narrowed to what the step declares, waits, and returns the
   state; Loamz rechecks the owner's current rights at each attempt (0009 amendments 2, 4 and 6). Code never runs in Airflow: a Python step is
   a Loamz job in gVisor. Executor: `LocalExecutor`, in the server's own account, one host to start.
5. **The frame.** Airflow's React UI inside the console exactly as MLflow's: own origin, theme by message, address follows, no menus of ours;
   a Pipelines item in the sidebar's Data engineering group opens it (Jobs stays for single jobs and schedules).
6. **Durable cross-database operations** (create inactive, activate on acknowledged generation; drop and erase fence first) as 0009 amendment 5.

## Risks to check in the spike

- The auth manager answers for every route class the UI uses in 3.4 (the views list, the grid, logs, XCom, audit log, task instance notes);
  a missing one must deny, never allow. Count them from `api_fastapi/core_api/routes` like the 130 request classes of MLflow.
- Team scoping really hides Dags, runs and logs of another team in lists and by id.
- A YAML Dag cannot be made to run anything but `LoamzStep` (the builder imports `uses:`; we only write it, never accept it).
- Logs: Airflow task logs show the operator's lines only; a run's real output stays behind the Loamz run API and its checks.
- Airflow's UI works under a prefix and in a frame (base URL, CSP, cookies) and its API server accepts our JWT cookie.
- Upgrade cost: the auth manager interface moves between minors (3.4 added views); pin and run the contract script in CI.

## Stages

1. **Spike (read-only, one day):** run 3.4.0 with `multi_team`, a `LoamzAuthManager` that trusts the door's signed JWT, two teams and two people;
   a hand-written YAML Dag per team; prove lists and ids across teams, denied connections, the UI in a frame. Output: this document amended, go or no go.
2. **Pipeline object and definition** (kind, privileges, schema, limits, OpenAPI), YAML writer, bundle folders, `LoamzStep`.
3. **Door, JWT, own origin, frame, sidebar item,** the same way as `mlflow-ui`.
4. **Triggers, pause, alerts, drop and erase,** console create screen, SDK `loamz pipelines`.
5. **Deploy role** in `loamz-deploy`, pin, contract script, hostile review.

## Decisions for the owner

1. Pipelines are a **Data engineering sidebar item** next to Jobs (recommended), not a tab of Jobs.
2. Beta **keeps a single Airflow** for all workspaces (teams), not one per workspace.

## Spike result (15 Nov 2026): go

`scripts/airflow-spike.sh` starts Airflow 3.4.0 in a throwaway folder (`multi_team`, two teams, a bundle per team, the YAML Dag importer on, one YAML
pipeline each) with `deploy/airflow/loamz_airflow/auth_manager.py`, and checks two people of two teams. It passes and cleans up after itself.

- **The auth manager is small** (about 130 lines): 8 abstract methods and `is_authorized_dag`; the rest refuse. Airflow derives every list filter
  from it (`get_authorized_dag_ids`), so no list needed our code.
- **Isolation held on every route class we tried**: `/api/v2/dags`, one Dag by id, its runs, tasks, versions, logs, event logs, Dag stats, the
  UI grid, structure and dependency routes, `~` wildcard runs and task instances. A person of another team gets 403 by id and nothing in lists;
  a person with no Dags gets 403 on the list. Trigger needs `run`, and was refused for the person without it.
- **Admin things are refused for everyone**: connections, variables, pools, configuration, plugins, providers, assets, Dag source. The menu is
  cut to "Dags". Global counts (`historical_metrics_data`) come back as zeros for a person with no runs, not other teams' numbers.
- **The session is a JWT in the cookie `_token`** (audience `apache-airflow`, claims `exp`, `iat`, `nbf`); the Data server can mint it with the
  shared `[api_auth] jwt_secret` (HS512). The UI and the API both accepted a cookie alone. The pages carry no `X-Frame-Options`, so the door's
  `frame-ancestors` is the only rule.
- **The YAML Dag format works as data**: `$schema: https://airflow.apache.org/schemas/dag/2026-10-30.json`, `dag_id`, `schedule`, `tasks`
  (`id`, `uses`, `needs`). The importer is off by default (`[dag_processor] dag_importer_configs`).
- **Seen, to handle at the door**: `/docs` and `/openapi.json` (Swagger) are open and the execution API (`/execution`, used by workers) must never
  be reachable from outside; the door forwards only `/`, static assets, `/ui/*` and `/api/v2/*` (and not `/api/v2/{connections,variables,...}` anyway).
- **Open questions for stage 3**: how the UI behaves with its cookie on the own origin under TLS (SameSite, as MLflow); task logs (the operator's
  lines only); a token renewal that does not reload the page; the YAML builder's `uses:` accepting any import path (we only write the file).

## Built (15 Nov 2026)

- **One Airflow, no teams.** The spike used `multi_team`; the build does not need it: a person's token lists the Dag ids they may see, run and change,
  computed from catalog grants, and Airflow's list filters and by-id checks do the rest. One bundle (the Dag folder the server writes), one
  Airflow for every workspace. Dag ids are `p_<catalog id without dashes>`, so they are unique across workspaces.
- **The pipeline object:** kind `pipeline`, privilege `CREATE_PIPELINE`; definition in `pipeline_defs` (steps of kind `sql`, `job`, `import`, at most 50 steps
  and 200 dependencies, cron of five fields, retries at most 5); `compute/pipelines/{model,store,service,api,door}.rs`. The file written for Airflow holds
  structure only (a test checks that a statement never reaches it). `resync` writes every file again after a start or a restore; a drop removes the file first.
- **Steps:** `deploy/airflow/loamz_airflow/operators.py` (`LoamzStep`) asks `POST /api/v1/airflow/steps` with the operator's one key; the server runs the
  step as the pipeline's owner with their rights now (`dispatch`), the same key for the same try returns the same run, and `GET /api/v1/airflow/steps/{run}`
  says how it went (only runs steps made). Python runs only as a Loamz job in gVisor.
- **The door** (`pipelines/door.rs`): `a-<workspace id>.<base>`, the cookie `loamz_af`, a one-time ticket, the person's token (HS512, five minutes, grants read
  at most once a minute), and a pass list: pages, `static/`, `ui/*`, `api/v2/*` except the administrative routes; documents, the worker interface and sign-in
  are not passed. The bridge script follows the console's theme and address like MLflow's.
- **Console:** sidebar item Pipelines (Data engineering), the framed page, a definition editor and **New pipeline** in the catalog.
- **Dev and test:** `scripts/lib-airflow.sh` starts it in `scripts/dev.sh` and `scripts/e2e-run.sh` (when `~/.cache/loamz/airflow-venv` exists); the browser test
  makes a pipeline, sees it in the frame, runs it and sees both steps succeed. `scripts/airflow-spike.sh` checks the isolation without the Data server.
- **Deploy:** `loamz-deploy` `roles/airflow` (three services, loopback, its own Postgres database, two keys in OpenBao), Caddy and the data role wired. Not yet run
  with Ansible.

Still to do: alerts on a failed run (reuse the schedule webhook), drop and erase of a pipeline's Airflow history (today only the file goes), a trigger button of ours
on the pipeline page, `loamz pipelines` in the SDK, and a hostile review round of the door and the access manager.

## Addendum: our own pipelines API and pages (contract, 15 Nov 2026)

The framed Airflow stays as "Open in Airflow". People use our own pages for the daily work; they need these routes (new module `compute/pipelines/overview.rs`,
reading Airflow through the same token the door mints, `service::access` for what the caller may see). All need a workspace member; a pipeline the caller may not see is 404.

| Route | Needs | Answer |
|---|---|---|
| `GET /api/v1/workspaces/{ws}/pipelines?q=&state=&limit=` | SELECT on each | `{items:[{id, name, path:"catalog.schema.name", description, owner, schedule, paused, steps:3, last_run:{id, state, started_ms, duration_ms}|null, next_run_ms|null}]}` |
| `GET /api/v1/workspaces/{ws}/pipelines/{id}/runs?limit=30&before_ms=` | SELECT | `{items:[{id, state:"queued|running|success|failed", trigger:"manual|schedule|api", started_ms, finished_ms, duration_ms, steps:[{id, state:"none|queued|running|success|failed|upstream_failed|skipped", loamz_run_id|null, tries, started_ms, finished_ms}]}]}` |
| `POST /api/v1/workspaces/{ws}/pipelines/{id}/runs` | EXECUTE | 202 `{id}`; unpauses nothing; 409 if paused |
| `POST .../pipelines/{id}/runs/{run}/cancel` | EXECUTE | 204 |
| `POST .../pipelines/{id}/runs/{run}/steps/{step}/retry` | EXECUTE | 204 (clears that step and what depends on it) |
| `PUT .../pipelines/{id}/pause`, `PUT .../pipelines/{id}/resume` | EXECUTE | 204 |
| `GET .../pipelines/{id}` already exists (the definition) | SELECT | add `schedule`, `paused`, `owner` |

A step's `loamz_run_id` is the Loamz run its dispatch made (`pipeline_step_runs`), so the console links the step to `/runs/{id}` with its logs, result and error: Airflow's own log
view is not needed. Console: list (name, last run dots, schedule, owner, next run, Run now, Pause), page with tabs Runs, Graph (steps coloured by state, edges from `needs`),
Definition (JSON editor today, a form later), Permissions, Audit; "Open in Airflow" opens the frame at that Dag. Agents (Loamz Agents triggers) start a run with the POST above.
