# 0014: Airflow in the console, the way MLflow is

Status: proposed 15 Nov 2026. Owner: the lead. Replaces the gateway-only design of [0009](0009-workflows.md) where they differ; the review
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
