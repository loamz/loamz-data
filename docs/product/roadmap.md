# Roadmap

Where Loamz Data is going: six big goals, what each means for a person, and where it stands. Small tasks live in `tasks/` and the
proposals; this page stays at the level of "what can people do". What each feature means: [requirements](requirements.md). How each is
built: [design](../design/), [proposals](../proposals/).

## The first beta

The owner and fewer than three invited customers use it for real work, on their own bucket and their own machines (or Modal account).
We run governance only. Billing is by hand, and lives in the private Loamz Cloud behind `Entitlements` and `UsageSink`.
Beta is reached when all six goals below are at "someone can rely on it".

## Six goals

### 1. A person can do their job without help
The console is built around what people come to do, not around our object model. Five journeys decide every screen: an admin sets up a
workspace and invites someone; an analyst finds a table and gets an answer; a data engineer schedules a job and finds out why it failed;
an ML engineer compares runs and promotes a model; anyone asks "who can see this?". Each journey is walked with real data, step by step,
and fixed where it stalls.
**Stands:** every screen exists (catalog, SQL, jobs, runs, compute, MLflow, workspace files, settings). They follow Databricks' layout but
have not been reviewed against the journeys. Next: write the journeys, review every step, redo the worst.

### 2. Data is governed, and the proof is checkable
Grants and ownership as in Unity Catalog, 404 for what you may not see, every refusal audited, row filters and column masks, erase that
really erases, a tamper-evident audit chain.
**Stands:** built and tested. Left: grants on storage and compute, and one `Principal` type.

### 3. Data comes in easily and answers fast
A file becomes a table in a click or one command; queries are fast on the customer's own compute; BI tools and notebooks connect.
**Stands:** import, append, replace, compaction, Arrow results and the BI connection (Flight SQL) work. Left: import from S3, results
streamed without waiting for the whole answer, and a published speed benchmark.

### 4. AI sits under the same governance
Experiments, models, prompts, traces and evaluations through the standard MLflow client; functions that agents can call as tools; agent
sandboxes with a governed way to read data; Loamz Agents connected to all of it.
**Stands:** the MLflow gateway is built (experiments, runs, models, prompts, files, traces, OpenTelemetry, evaluation with code
scorers), with console screens, and functions are merged. Left: Loamz Agents connected (traces out, prompts by alias, evaluation jobs),
agent sandboxes, evaluation datasets, and judges that call outside models (needs a safe egress path).

### 5. Work runs by itself and tells you when it breaks
Jobs, schedules, ingest of new files, maintenance, alerts, and workflows made of several steps.
**Stands:** jobs, schedules, run-now, scheduled ingest and failure alerts work. Left: multi-step workflows (the Airflow-style design),
and a run page that explains a failure in plain words.

### 6. It is safe to run for other people
Deployed from `loamz-deploy` with backups and a proven restore, secrets in OpenBao, limits an admin sets, a hostile security review of
what is built, docs a customer can follow, and tests that prove each promise.
**Stands:** deployment roles are written (including MLflow), nothing is deployed to a real server yet, and the beta gates review has not
started. Needs the owner: a real server and DNS, the Keycloak realm, the AWS account, the first customers' storage providers, mail.

## The way there

1. **Make the console right** (goal 1) while the remaining console work lands.
2. **Prove what is built** (goals 2, 4, 6): the beta gates checklist and the hostile review, then fix what they find.
3. **Connect Loamz Agents and build workflows** (goals 4, 5).
4. **Deploy once, for real**, and rehearse a whole customer day on it as the owner (goal 6).
5. **Invite the first customers.**

## After the beta

Bigger bets, in no fixed order: lineage, enterprise identity (SCIM, enforced MFA), more compute providers, personal-data tooling, the
hosted Loamz Cloud with billing, and a marketplace of functions and prompts. Decided by what the first customers ask for.

> **Note:** this roadmap is a plan, not a promise. Built features are marked in the Today column.

## Full roadmap

✅ built · 🛠️ in progress · 📅 planned · ❓ under consideration

| feature | area | today | phase 1 | phase 2 | phase 3 | phase 4 | after beta |
|---|---|:-:|:-:|:-:|:-:|:-:|:-:|
| **Identity and access** | | | | | | | |
| Sign-in with OpenID Connect (Keycloak) | identity | ✅ | | | | | |
| Organization decides who can use which workspace | identity | ✅ | | | | | |
| Groups as principals | identity | ✅ | | | | | |
| First login: a default admin creates organizations and adds people | identity | ✅ | | | | | |
| Service principals in a workspace | identity | ✅ | | | | | |
| Federation and MFA enforced | identity | | | | | 📅 | |
| Enterprise extras: SCIM sync, SSO integrations, long audit retention | identity | | | | | | ❓ |
| **Governance** | | | | | | | |
| Grants, ownership and inheritance (Unity Catalog privileges) | governance | ✅ | | | | | |
| 404 for what you cannot see; every refusal audited | governance | ✅ | | | | | |
| Tamper-evident audit chain | governance | ✅ | | | | | |
| Apps act as a principal, never with more access | governance | ✅ | | | | | |
| A catalog belongs to one workspace | governance | ✅ | | | | | |
| Grants on compute and storage | governance | | 📅 | | | | |
| Row filters and column masks, enforced by rewriting the statement on the server | governance | ✅ | | | | | |
| Lineage | governance | | | | | | ❓ |
| Erase a person's data; the audit chain stays verifiable (`/audit/verify`) | governance | ✅ | | | | | |
| Personal data: column tags, retention, erasure across table snapshots | governance | | | | | | ❓ |
| **Data** | | | | | | | |
| Catalogs, schemas, tables, views, volumes | data | ✅ | | | | | |
| Iceberg REST catalog: read, write, commit | data | ✅ | | | | | |
| Bring data in from a file: `loamz import` (CSV, Parquet), written straight to storage | data | ✅ | | | | | |
| Bring data in from the console, from a volume file or an https address (create, append, replace) | data | ✅ | | | | | |
| Bring data in from an S3 location, database connectors | data | | | | | | 📅 |
| File index at commit, pruning before reads | data | | | 📅 | | | |
| Compaction and snapshot expiry, on demand or on a schedule | data | ✅ | | | | | |
| Sort on write | data | | | 📅 | | | |
| Functions (SQL, Python) as governed objects and agent tools, run in sandboxes as the caller (0008) | data | | | | 📅 | | |
| MLflow ML: experiments, runs, models, through a governing gateway in front of the upstream server (0008) | data | | | | 📅 | | |
| MLflow GenAI: traces, evaluations, prompts; Loamz Agents sends its traces and loads its prompts here (0008) | data | | | | 📅 | | |
| Materialized views | data | | | | | | ❓ |
| Search across workspace catalogs by name, description, tag and owner; return only visible securables | data | ✅ | | | | | |
| Data quality checks | data | | | | | | ❓ |
| **Compute** | | | | | | | |
| Jobs on machines, each run in gVisor | compute | ✅ | | | | | |
| Serverless SQL | compute | ✅ | | | | | |
| Active-run cap per organization | compute | ✅ | | | | | |
| Benchmark of the query path (`bench/run.py`) | compute | ✅ | | | | | |
| Warm engine (Rust, DuckDB, all cores) on machines: 0.19 to 0.29 s warm in gVisor | compute | ✅ | | | | | |
| The same warm engine on serverless (Modal) | compute | | | 📅 | | | |
| A statement's whole result as an Arrow file read by a signed address, or as Parquet saved in the person's volume | compute | ✅ | | | | | |
| Arrow results streamed while the statement runs | compute | | | 📅 | | | |
| Ranged reads instead of downloading tables, through the storage broker with a shared cache (measured: a column or a filter moves a fraction of a file) | compute | ✅ | | | | | |
| Credential cache: the same table read twice asks the store once | compute | ✅ | | | | | |
| Notifications instead of polling (a waiting request and the agent are woken when work is queued or a run ends) | compute | ✅ | | | | | |
| Sandboxes for agents: a thread's results and files in the person's volume, read through the storage broker (proposal 0006) | compute | | | | 🛠️ | | |
| Run cap per workspace (below the organization's), set by account admins | compute | ✅ | | | | | |
| Sandbox lifecycle (create, idle, stop, delete) | compute | | | | | 📅 | |
| Job schedules (cron and interval) and failure alerts to a webhook | compute | ✅ | | | | | |
| Workflows: Apache Airflow behind a governing gateway; a pipeline is a catalog object whose steps are Loamz jobs (0009) | compute | | | | | 📅 | |
| Triggers (on a table change) | compute | | | | | | ❓ |
| **Storage** | | | | | | | |
| S3-compatible store; short-lived credentials scoped to one folder (R2) | storage | ✅ | | | | | |
| Credentials and locations per workspace; paths never overlap | storage | ✅ | | | | | |
| A catalog on a registered location (its root is the location's folder) | storage | ✅ | | | | | |
| A store per location: a customer's own bucket (RustFS proven; MinIO and R2 gated on conformance tests; AWS needs our own AWS identity) | storage | ✅ | | | | | |
| Write-only storage credentials in OpenBao: rotate, check, delete | storage | ✅ | | | | | |
| External objects and storage grants | storage | | | | | | 📅 |
| Credentials through STS (RustFS; S3 untested) | storage | ✅ | | | | | |
| Default storage on RustFS, nothing to set up (development) | storage | ✅ | | | | | |
| Defined behavior when access is revoked | storage | | | | | 📅 | |
| **Secrets and recovery** | | | | | | | |
| Every secret in OpenBao; the server keeps references (dev: OpenBao in compose) | secrets | ✅ | | | | | |
| Production OpenBao: three-share unseal and root token revoked (proven on a test host); audit device, snapshots and a tested restore still to prove | secrets | | | | | 🛠️ | |
| One sign-in for operator tools: OpenBao and RustFS through Keycloak (development) | identity | ✅ | | | | | |
| The same in production: the realm template and each tool's settings (written, being tested) | identity | | | | | 🛠️ | |
| Tables readable without our server (version hint) | recovery | ✅ | | | | | |
| Backups of the catalog and sign-in (`scripts/backup.sh`) and a restore check (`scripts/restore-check.sh`) | recovery | ✅ | | | | | |
| Break-glass: an owner reads the bucket credential from OpenBao, audited (development) | recovery | ✅ | | | | | |
| Continuous (WAL) archiving and the same in production (daily backup and weekly restore check written, WAL next) | recovery | | | | | 🛠️ | |
| **Platform** | | | | | | | |
| Web console | platform | ✅ | | | | | |
| Versioned public API, OpenAPI | platform | ✅ | | | | | |
| Metrics: `/metrics` (request counts and times, queued and running runs), behind a vault token | platform | ✅ | | | | | |
| Traces | platform | | | | | 📅 | |
| Outbound traffic denied by default | platform | | | | | 📅 | |
| Production deployment (`*.data.loamz.com`) | platform | | | | | 🛠️ | |
| Limits an organization's admin sets (`Entitlements`: who may use SQL, jobs, compute) | platform | ✅ | | | | | |
| Durable usage events (outbox) and cost allocation (`UsageSink`) | platform | | | | | | 📅 |
| Self-hosted install: guide, one-organization default, upgrades | platform | | | | | | 📅 |
| Loamz Cloud: sign-up, plans, billing, one private service for every product | platform | | | | | | 📅 |
| Hybrid: our control plane, the customer's bucket and machines | platform | | | | | | ❓ |
| Sharing data across organizations | platform | | | | | | ❓ |
| Access tokens, a command-line tool and a Python SDK | platform | ✅ | | | | | |
| SQL connection for BI tools (Arrow Flight SQL, JDBC) | platform | | | | | ❓ | |
| Abuse protection: invite-only start, API rate limits, request-size limits, suspend an organization | platform | | | | | 🛠️ | |
| Prepaid or spend cap | platform | | | | | | ❓ |
| Safe upgrades: forward-only migrations, neighbouring versions work together | platform | | | | | ❓ | |
| Dependency checks in CI, releases with an SBOM, a threat model (signing is not done) | platform | ✅ | | | | | |
| User documentation site (private, at `data.loamz.com/docs`; built, not yet published) | platform | ✅ | | | | | |
| Cost budgets and alerts per workspace | platform | | | | | | ❓ |
| Compliance (SOC 2) and data residency by region | platform | | | | | | ❓ |
| Audited support access, status page, incident process | platform | | | | | | ❓ |
| Terraform provider | platform | | | | | | ❓ |
| Free tier of Loamz Cloud, when funded | platform | | | | | | ❓ |
