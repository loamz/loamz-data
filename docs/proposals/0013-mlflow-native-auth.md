# 0013: MLflow's own access control, with Loamz as identity and source of grants

Status: study done 15 Nov (read from the MLflow v3.18.0 repository and its docs); a spike is next. Owner: the lead. Replaces the route-by-route approach of 0011 stage 3 for everything except what MLflow cannot know.

## Why

MLflow does a great deal: experiments, runs, traces, sessions, models, prompts, evaluation, datasets, judges, review queues, issues, dashboards, playground, AI Gateway, skills, MCP registry. About 200 REST routes plus gateway, skills, MCP, OTLP and GraphQL. Hand-mapping each of them (`ai/mlflow/ui.rs`, the gateway) leaves most features empty or hidden and breaks on every release. MLflow already has the enforcement layer; we should supply who the caller is and what they may do, and let MLflow enforce.

## What MLflow 3.18 has (evidence)

| Piece | Where | What it gives |
|---|---|---|
| Auth plugin | `mlflow/server/auth` (about 12,000 lines, Apache-2.0), started with `--app-name basic-auth` | Checks every route class (130 request classes) with validators, and filters search and list answers (registered models, versions, scorers, review queues, gateway endpoints/models/secrets, skills, MCP, jobs, artifacts). |
| Pluggable identity | `authorization_function = module:function` in the auth config (docs `self-hosting/security/custom.md`) | One function returns the caller (`werkzeug Authorization`) or a 401. Ours can trust the door. |
| RBAC | docs `role-based-access-control.mdx` | Roles are lists of `(resource_type, pattern, permission)`. Permissions READ, USE, EDIT, MANAGE, DENY (explicit deny, from 3.17). Direct grants without a role also exist. |
| Resource types | same | experiment, registered model, prompt, scorer, gateway secret / endpoint / model definition, MCP server, workspace; sub-resource tiers run, trace, assessment, logged model, review queue, model version, prompt version, scorer version, MCP server version. |
| Workspaces | docs `self-hosting/workspaces/*`; `--enable-workspaces`, header `X-MLFLOW-WORKSPACE` | A `workspace` column on experiments, registered models, evaluation datasets, skills, jobs and gateway tables; workspace-scoped roles; seeded `admin` (MANAGE) and `user` (USE) roles per workspace; `default_permission` and `grant_default_workspace_access` for the reserved workspace; admin UI at `/admin`. SQL backends only. Tools: `mlflow db move-resources` (not for gateway rows) and `migrate-to-default-workspace`. |
| Creator-as-owner | auth `set_can_manage_experiment_permission` and prompt equivalent | The creator of an experiment or prompt gets MANAGE on it automatically. |
| Third-party reference | `mlflow-oidc-auth` plugin; `examples/jwt_auth` | OIDC and token identity are a known pattern. |

## Fit with Loamz

| Loamz | MLflow |
|---|---|
| Workspace (site `w-<id>`) | MLflow workspace named from the id; door sets `X-MLFLOW-WORKSPACE` |
| Person (OIDC subject) | MLflow user, created on first sight; identity function trusts the door's signed header |
| Workspace member / admin | role `<ws>/user` (USE) / `<ws>/admin` (MANAGE) |
| Group | a role carrying the grants; person assigned to it |
| Catalog grant on `catalog.schema.name` | a role grant `(experiment | registered_model | prompt | scorer | gateway_*, <name or id>, READ/USE/EDIT/MANAGE)` |
| Catalog hierarchy (grant on a schema or catalog) | wildcard role grant on the type, or expanded to the objects under it |
| No access = 404 | MLflow answers 403 or filters the list; the door turns a refusal into 404 |
| Audit | every MLflow write is also recorded by the door |

## What MLflow cannot express (stays ours)

1. **Trace privacy per person.** Trace grants are wildcard-only ("sub-resource tiers are wildcard grain only"): `(trace, *, READ)` or `DENY`, never "only traces I made". Our per-person filter stays in front of trace routes, or traces are all-or-nothing per experiment.
2. **Catalog inheritance and ownership** are Loamz's. A sync service writes MLflow roles and grants from catalog grants (on grant change, on object create and drop, and a periodic reconcile), never the other way round.
3. **Object names.** MLflow names are free text; ours are `catalog.schema.name` catalog objects. The door and the sync keep them in step; creation goes through our checks.
4. **Erase, drop, quotas, provider keys (OpenBao), egress, audit** stay ours.
5. **Registered model and prompt grants are keyed by name**, and renames are refused while role grants exist on the name: renames must go through us.

## Risks

- Sync drift between catalog grants and MLflow roles. Mitigation: one-way sync, a reconcile job, and a test that compares them.
- Dependence on MLflow's auth tables and the admin client API across upgrades. Mitigation: pin the version, a contract test in CI.
- The UI calls `users/current`, roles and admin routes; with our identity function these must answer coherently (or the account menu stays hidden).
- Deny by default: `default_permission = NO_PERMISSIONS` and `grant_default_workspace_access = false`; a route not covered by a validator must be refused by a catch-all in the door.
- Existing data uses our name prefix; moving to native workspaces needs a migration (`mlflow db move-resources` helps except for gateway rows).
- MLflow must run only behind the door (loopback), or the identity function is a bypass.

## Plan

1. **Spike (next).** MLflow with `--app-name basic-auth --enable-workspaces` and a stub `authorization_function` that reads a signed header; the door adds the header and `X-MLFLOW-WORKSPACE`; a script creates two people and two workspaces and one experiment each, and the real UI is browsed as each. Pass: person B sees nothing of A's, writes by a READ person are refused, lists are filtered, and the frame works with no hand-written route whitelist.
2. **Sync design and prototype** from catalog grants to roles, for experiments and models first.
3. **Cut over feature by feature**; the old whitelist shrinks as each feature passes the spike's tests.
4. **Own address, production wiring, version pin, real-UI CI gate** (as in the plan for 0011).

## Spike result (15 Nov): it holds

MLflow 3.18.0 (`mlflow[auth]`) with `--app-name basic-auth --enable-workspaces`, `default_permission = NO_PERMISSIONS`, and a 30-line `authorization_function` that accepts only an HMAC-signed header from the door (and creates the MLflow user on first sight). The real UI was browsed through a header-injecting stand-in for the door; REST was driven as admin, ana (team-a), bob (team-b) and cy.

| Check | Result |
|---|---|
| Person with no role creates in a workspace | refused (403) |
| Admin assigns `team-a/user` to ana, `team-b/user` to bob | works; each creates experiments in their own workspace |
| Same name in two workspaces (`churn`, `fare`) | allowed: **no name prefix needed** |
| Ana reads bob's experiment id, through either workspace header | refused |
| Lists | filtered: ana sees only her workspace's experiments; bob asking in team-a sees none; the UI's workspace picker offers ana only `team-a` |
| A READ person (cy, one role with one `experiment READ` grant) | reads that experiment, lists only it, cannot read the other, cannot tag, cannot create |
| Plain member against the access system | cannot create or delete workspaces, assign roles (not even to herself), create users or make anyone admin |
| `(gateway_secret / endpoint / model_definition, *, DENY)` role | blocks a USE member from creating provider keys, and she still creates experiments |
| No identity, or a forged one | 401 |
| Real UI as ana / bob | full sidebar, GenAI/Model training switch, workspace picker, her name in the corner, **no failing request** |
| Creator-as-owner | ana could delete the experiment she made |

### What the door and the sync must still do
1. **Block** `ajax-api/3.0/mlflow/assistant/*` (the MLflow Assistant runs a coding agent on the server host; it answered 200 to a plain member), and keep `/admin` (role editor) and workspace create/delete away from people; Loamz owns those.
2. **Strip** any client-sent `X-Loamz-Identity` and workspace header; set both from the verified session. MLflow must listen on loopback only.
3. **Turn refusals into 404** (MLflow answers 403 "Permission denied").
4. **Provider keys:** a seeded `<ws>/user` role (USE on everything) lets a member create gateway secrets. The sync must give members per-type roles or add the DENY role above; creation of provider keys is a Loamz admin action backed by OpenBao.
5. **Role names are readable by members** (`roles/list` answers 200): keep role names free of sensitive text.
6. **Name reuse:** a soft-deleted experiment still holds its name (`churn` could not be re-created in team-a after ana deleted it): drop must rename it first, as the current code does.
7. **Traces** are per experiment only (wildcard tier); our per-person filter stays in front of trace routes (documented, not exercised in this spike).
8. Workspaces and people are created by the sync from Loamz (admin API), not by users.

### Decision

Go. Next: the sync design and prototype (catalog grants to roles and grants for experiments and models first), the door rewrite (identity header, workspace header, blocks, 404s, and the old whitelist removed), and a migration from the name prefix to native workspaces.
