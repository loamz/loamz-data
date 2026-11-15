# Integrating an open-source tool

MLflow (0013) and Airflow (0014) went in the same way. This page is that way, so the next tool (an AI gateway, Superset, Feast, a model server) takes
days and any agent can do its share. Open source first: we write the seam in front of the tool (sign-in, access, audit), never the engine.

## The nine steps (each has an output you can check)

| # | Step | Output |
|---|---|---|
| 1 | **Proposal** | `docs/proposals/00NN-<tool>.md`: why this tool (licence, what was rejected), what Loamz adds, the risks, the wireframe, the OpenAPI paths. Committed before any lane starts. |
| 2 | **Spike** (read-only, one day, go or no-go) | `scripts/<tool>-spike.sh`: the real tool in a throwaway folder, a stub of our access plugin, two people, and checks that one cannot see or run the other's. The proposal gets a "Spike result" section. |
| 3 | **Identity** | The tool listens on loopback only. Its own plug-in point for sign-in and access (MLflow `authorization_function`, Airflow auth manager, Superset security manager) trusts only a token the Data server signs, and refuses whatever it does not recognise. Code in `deploy/<tool>/`. |
| 4 | **Catalog object**, if the tool has things | A kind, its privileges, a definition table (data, never code a person wrote), drop and erase as durable tasks, search and the Permissions tab for free. |
| 5 | **Server module** | `server/server/src/<area>/<tool>/{model,store,service,api,door}.rs`. The door gives the tool its own origin (`m-`, `a-`, ...), a one-time ticket, a cookie, a short token for the person, and a pass list of paths. |
| 6 | **Console** | A sidebar item opening the framed tool (theme, address and ticket renewal go through the bridge script), or custom pages from a wireframe. Creation and definitions are ours; the frame never writes what governance must decide. |
| 7 | **Dev and test** | `scripts/lib-<tool>.sh` (sourced by `dev.sh` and `e2e-run.sh`), tests on SQLite and PostgreSQL for each route, a browser step in `web/e2e/workflow.spec.mjs`. |
| 8 | **Deploy** | `../loamz-deploy/roles/<tool>`: loopback check, its own database over the local socket, keys in OpenBao, Caddy forwarding to the Data server (never to the tool), an ops doc. |
| 9 | **Docs and memory** | `docs-site/docs/console/<tool>.md`, README badge, the platform map row, a note on the upgrade rule: rerun the spike before any version change. |

## Rules that came from the first two

- **Deny by default.** The access plug-in answers every question the tool asks; one it does not know is refused. A new route class is a test, not an exception.
- **The definition is data.** People never upload Dags, dashboards-as-code or scripts the tool would run on its own host. The server writes the files from a checked definition; what runs, runs as a Loamz job in gVisor.
- **Runs as the owner, now.** Anything the tool does for a person calls the Data API with that person's rights as they are at that moment, never as a service with its own power. A lost right fails the step.
- **One key for the tool's workers.** What a worker holds can only ask the Data server to do the work, never read data or secrets itself. Keys are 64 characters or more, in OpenBao.
- **Own origin.** The tool's scripts must not be able to read the console's sign-in: another origin, a cookie of its own, `frame-ancestors` for the console only.
- **Pin and spike.** The version is pinned with its constraints; an upgrade reruns the spike.
- **Cut the menu.** Hide what is not governed yet (settings, admin, docs, the user menu), in the page and refuse it at the door.

## Who does what

| Part | Lane |
|---|---|
| Proposal, spike, identity plug-in, door, security, server seams, deploy role | the lead |
| Console pages and flows from the wireframes (design system only), SDK and CLI surfaces | Antigravity |
| Self-contained backend modules from a checklist (an indexing job, a connector, an adapter) | Codex |
| Tests, a hostile review of the door and the plug-in, docs checks | Copilot |

Two agents never edit one directory in a wave. Contracts (OpenAPI, definition schema, wireframe) are committed first; briefs start from `tasks/_template.md`.
The lead integrates with `scripts/integrate.sh` and runs `scripts/full-check.sh` once. See also [workflow.md](workflow.md).

## Where the code to copy is

The step-by-step map of files and patterns, with the commits to `git show`, is [reference-implementations.md](reference-implementations.md). In short:

`ai/mlflow/{door,native}.rs` and `compute/pipelines/{door,service}.rs` (doors), `governance/workspaces/ui_session.rs` (tickets and cookies),
`deploy/mlflow/loamz_auth.py` and `deploy/airflow/loamz_airflow/` (access plug-ins), `scripts/lib-mlflow.sh` and `scripts/lib-airflow.sh`, `scripts/airflow-spike.sh`.
The two doors share most of their code; extracting it into one framed-tool door is the first refactor (a tool then needs about 200 lines).
