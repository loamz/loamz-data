# 0015: AI Gateway and Playground

Status: proposed 15 Nov 2026; spike done the same day, **go** (result at the end). Owner: the lead. Wave 1 of [the platform map](../product/platform-map.md); follows [integrating a tool](../process/integrating-a-tool.md).
Builds on 0013 (MLflow with its own roles and workspaces).

## What MLflow 3.18 already gives (read from the installed package)

- **Endpoints, model definitions and secrets** (gateway tables with a `workspace` column), an OpenAI-compatible surface (`/gateway/mlflow/v1/chat/completions`,
  embeddings, responses), an Anthropic messages route, per-endpoint invocation (`/gateway/{endpoint}/mlflow/invocations`), pass-through for provider-native calls,
  and fallbacks across providers.
- **Budget policies** (`gateway/budget.py`, in-memory or Redis trackers): spend by scope, an action when exceeded, a webhook, spend recomputed from trace history.
- **Guardrails**, **UC-function tools**, and a **trace for every call** with token and cost attributes (so Playground, evaluation and cost views come from the same traces).
- **Its own access control** for `gateway_secret`, `gateway_endpoint` and `gateway_model_definition` (0013): a member needs a grant to use an endpoint.

So we do not write a gateway. We govern the one that is there.

## What Loamz adds

1. **Provider keys live in OpenBao.** MLflow encrypts stored secrets with a key-encryption passphrase (an environment setting): ours comes from OpenBao, never from a
   file in the repo, and creating a provider key is a workspace-admin action (their MLflow role `admin`). Rotation: new passphrase, re-encrypt, audited.
2. **Who may use which endpoint** is a grant (USE) in MLflow, synced from the console's Permissions dialog like experiments are (`sync_person`). Members are denied
   by default; the seeded workspace `user` role must not carry USE on gateway kinds.
3. **One door for programs.** The SDK, Loamz Agents and the editor call `/api/v1/workspaces/{ws}/gateway/v1/chat/completions` (OpenAI shape) with a Loamz token;
   the door signs the person's identity and forwards, so every call is traced and budgeted under the right person. Agents calling for a person keep the pair of rights.
4. **Budgets people can read:** per person, per endpoint and per workspace, shown in the console; an exceeded budget answers 429 with a plain reason and writes an alert row.
5. **Playground** is MLflow's own (open source first), framed in the console: pick an endpoint you may use, chat, load and save prompt versions. Its calls go
   through our door (see "Playground" under Built), never straight to MLflow's gateway.
6. **MLflow's gateway administration** (`#/gateway`: keys, endpoints, budgets, guardrails) is never reachable from the frame, for anyone; the console's AI Gateway page (ours)
   is where admins manage it, with audit entries, and where everyone with a grant sees usage.

## Spike (one day, go or no-go) `scripts/gateway-spike.sh`

On the native-mode MLflow of `scripts/lib-mlflow.sh`, with a fake OpenAI-compatible provider on loopback:
- an admin creates a secret and an endpoint through the door; a member gets 404 on both, and 403 on invoking until granted USE; after the grant the call works and a trace appears;
- the KEK comes from an environment value read from OpenBao and the stored secret is not readable from the database;
- a budget policy of one cent refuses the second call with the budget error and fires the webhook;
- two workspaces: an endpoint of one is invisible to the other.
Go if all four hold; the proposal then gets a result section as 0013 and 0014 did.

## Build (after the spike)

| Part | Lane |
|---|---|
| Door route for `gateway/v1/*` (identity, workspace header, streaming), KEK from OpenBao, grant sync for the gateway kinds, budget and usage read API, deploy | lead |
| Playground page, usage page, endpoint pickers in the SDK and CLI (`loamz.ai.chat`) | Antigravity |
| Usage and budget accounting rollups per person (from traces), alert rows for exceeded budgets, notification path shared with schedules | Codex |
| Hostile review of the door (SSRF through custom endpoints, key leakage in traces, streaming), tests | Copilot |

## Not here

Hosting open-weight models (that is serving, wave 2: vLLM behind the same gateway as an endpoint), fine-tuning, and a marketplace of providers.

## Open decisions

1. MLflow's gateway (recommended: already installed, governed by 0013) or LiteLLM as the engine. LiteLLM has more providers; MLflow has our access model and traces already.
2. Which providers the beta lists (OpenAI, Anthropic, and an OpenAI-compatible URL for self-hosted).

## Spike result (15 Nov 2026): go

`scripts/gateway-spike.sh` starts MLflow 3.18 the way Loamz runs it (native roles and workspaces, the door's signed identity), a fake https model provider, and the
key-encryption passphrase from the environment; `scripts/gateway_spike.py` drives it as the door would. All 16 checks hold:
- an admin creates a provider key, a model definition and an endpoint; a member with no grant sees no endpoints, cannot create a key and cannot call the endpoint;
- the admin's call is answered by the provider; after `USE` on the endpoint the member's call works, the member sees that endpoint only, and `USE` does not let them create one;
- another workspace has no endpoints and cannot call this one's;
- the provider key is not readable in MLflow's database; every call leaves a trace in the endpoint's experiment (written just after the answer);
- a workspace budget refuses calls once spent.

Findings that change the design:
- **LiteLLM is already inside MLflow's gateway**, so decision 1 is settled: MLflow's gateway gives LiteLLM's providers and our access model.
- **Grants are keyed by the endpoint's generated id (`e-...`), not its name.** The sync must write the id.
- **Budgets are written only by MLflow's global admin** (our service identity), and have only the scopes `GLOBAL` and `WORKSPACE`. So a workspace admin sets one through our own
  route (we check they are an admin, then write as the service), and budgets per person or per endpoint are ours: accounting from traces (Codex lane).
- **A provider's `api_base` must be https**, and MLflow refuses private addresses (SSRF guard) unless `MLFLOW_GATEWAY_API_BASE_ALLOW_PRIVATE_IPS` is set. A customer's own model inside
  their network needs that; we set it only on the host's decision, and the door never forwards a caller's own address.
- The key-encryption passphrase is `MLFLOW_CRYPTO_KEK_PASSPHRASE` (with `MLFLOW_CRYPTO_KEK_VERSION` for rotation): the deploy role reads it from OpenBao into the service's environment.
  Without it MLflow uses a published development passphrase, so the Data server must refuse to start the gateway in native mode without one.

Next: the door route for `gateway/v1/*` (stage 1 of the build table), then the console.

## Contract for the lanes (15 Nov 2026)

Routes the lead builds (door and MLflow proxy, `ai/gateway/`) and Codex/Antigravity use. All under `/api/v1/workspaces/{ws}/gateway`.

| Route | Needs | Shape |
|---|---|---|
| `POST /v1/chat/completions`, `POST /v1/embeddings` | USE on the endpoint | OpenAI shape in and out, streaming with `stream:true`; `model` is the endpoint name; 429 with `{detail, budget:{scope,spent_usd,amount_usd}}` over budget |
| `GET /v1/models` | member | `{data:[{id:"chat", provider:"openai", model:"gpt-4o-mini", kind:"chat|embedding", budget_left_usd|null}]}` only what the caller may use |
| `GET /endpoints`, `POST /endpoints`, `DELETE /endpoints/{id}` | admin (list: member, as `/v1/models` plus ids) | `{id, name, description, kind, models:[{provider, model, secret, weight, fallback_order}], used_by, created_ms}`; POST `{name, description, kind, models:[{provider, model, secret, weight}]}` |
| `GET /secrets`, `POST /secrets`, `PUT /secrets/{name}`, `DELETE /secrets/{name}` | admin | `{name, provider, api_base|null, created_ms, last_used_ms}`; the key is write-only (POST/PUT `{name, provider, api_key, api_base?}`), never returned |
| `GET /endpoints/{id}/access`, `PUT /endpoints/{id}/access` | admin | `{principals:[{principal:"user:<id>|group:<name>|sp:<client>", can:"use"}]}`; the lead syncs it to MLflow roles |
| `GET /usage?by=person|endpoint|day&since_ms=&until_ms=` | admin: everyone's; member: own | `{items:[{key, label, requests, input_tokens, output_tokens, cost_usd}], total:{...}}` (Codex: `ai/gateway/usage.rs`, from traces) |
| `GET /budgets`, `PUT /budgets`, `DELETE /budgets/{id}` | admin | `{items:[{id, scope:"workspace|person|endpoint", target|null, amount_usd, period:"day|week|month", action:"alert|reject", spent_usd, resets_ms}]}` (Codex enforces person and endpoint scopes; workspace scope also written to MLflow by the lead) |
| `GET /traces?endpoint=&person=&limit=` | admin / own | `{items:[{id, endpoint, person, at_ms, input_tokens, output_tokens, cost_usd, latency_ms, status, mlflow_trace_id}]}` |

Console (Antigravity): sidebar AI/ML gets **Playground** (MLflow's own, framed; see Built) and **AI Gateway**; AI Gateway has tabs Endpoints (table, create dialog, access dialog), Keys (write-only), Usage (by person, endpoint, day, with a small bar chart), Budgets, Traces.

## Built (15 Nov 2026)

- **Door and management** (`ai/gateway/{door,endpoints}.rs`, `ai/mlflow/{gateway_client,gateway_access}.rs`): `gateway/v1/{chat/completions,embeddings,models}`, endpoints, provider keys (write-only, never in an answer), access (`gateway_access`, synced to MLflow as `USE` on the endpoint's generated id inside `native::wanted_grants`), all audited. A call is forwarded to MLflow **as the person**, so MLflow's own roles hold and its trace names them; answers stream. Embeddings use the endpoint's invocations. Members get 404 for everything they may not use. **An agent acting for a person** (the Agents service, `sp:loamz-agents`) gets what both may use: an endpoint is usable only if the person *and* the agents service were each given it, or are admins of the workspace (`gateway_access::usable_by_sides`). To let agents use an endpoint, an admin adds the principal `sp:loamz-agents` to the endpoint's access list (`PUT …/endpoints/{id}/access`) and has the agents service assigned to the workspace as a user (`PUT …/members`); without that, an agent's call for anyone, admins included, is 404. MLflow's own roles stay the person's: they are synced for the person alone, never narrowed by the agent.
- **Keys:** MLflow encrypts them with `MLFLOW_CRYPTO_KEK_PASSPHRASE`; the Data server refuses to store a key until `LOAMZ_DATA_GATEWAY_KEK_REF` (the same value, from OpenBao) is set. Dev, e2e and the deploy roles set it.
- **Usage, calls and budgets** (`ai/gateway/{usage,budgets,api}.rs`): a rollup every 30 s (`LOAMZ_DATA_GATEWAY_SYNC_SECONDS`) copies MLflow's traces (person from `mlflow.auth.username`, tokens from `mlflow.trace.tokenUsage`) into `gateway_calls`, once per trace; usage by person, endpoint or day; the call list; budgets of the workspace, a person or an endpoint over a day, week or month (UTC), enforced in the door (429 when a `reject` budget is used up; `alert` budgets log once per window until the shared notifier exists). Cost is estimated from token counts with a price table (unknown models cost nothing); spend lags the rollup by up to 30 s.
- **Tests:** `tests/it/gateway.rs` (a fake MLflow with roles, grants, endpoints, keys and traces), step 16 of the browser test (real MLflow and a fake https provider through the door; usage counted from the real trace), `scripts/gateway-spike.sh`.
- **Not yet:** MLflow's own budgets are not written (ours cover every scope), the alert notification waits for the shared notifier (T-DATA), streaming responses are not counted until their trace lands (the rollup catches them), MLflow's Playground has no tools from our functions (its own tool box is a text form), and its "Query endpoint" box (on an endpoint's page, which is gateway administration) is not served.

### Playground (28 Nov 2026)

The owner chose MLflow's own Playground over ours (the console page `Playground.tsx` is deleted). MLflow 3.18 has a Playground tab per experiment
(`#/experiments/<id>/playground`). Recorded from the real page (`web/e2e/mlflow-playground.mjs`, driven by `scripts/mlflow-playground-smoke.py`), what it asks of
the door under `/mlflow-ui/`:

| Request | When | Served by |
|---|---|---|
| `GET ajax-api/3.0/mlflow/gateway/endpoints/list` | on opening, and again whenever the page refreshes it | `ai/gateway/playground.rs`: `door::usable` (admins: all; others: only what `gateway_access` grants), chat endpoints only, in MLflow's shape without provider key ids or names, makers or the trace experiment |
| `POST gateway/mlflow/v1/chat/completions` `{model, messages}` | Submit | `door::forward`, the same path as `/gateway/v1/chat/completions`: usable check (404 otherwise), roles synced, budgets (429), MLflow as the person, usage by the rollup |
| `GET ajax-api/3.0/mlflow/gateway/secrets/list`, `.../secrets/config`, `.../provider-config`, endpoint `get`, bindings, budgets, guardrails, and every write | endpoint and key pages, and once from the Playground | 404, deny by default (`playground::about`/`allowed`) |
| `POST ajax-api/2.0/mlflow/runs/search`, `registered-models/search` (prompts), `graphql` | experiment context, "Load prompt" | the existing door |

Before this, in native mode the door passed any gateway call to MLflow as the person, so a message from the page skipped our budgets and a workspace admin (MLflow role `admin`) could
reach MLflow's gateway administration, and the masked key list, through the frame. Now none of it is. `features_enabled.gateway` stays MLflow's own answer (true) in native mode,
because the Playground tab needs it; the `#/gateway` sidebar link stays hidden. The sidebar's Playground item opens the frame at the first experiment the person can see (MLflow's Playground
belongs to an experiment); with none, the console says to create one in a schema of the Catalog. Tests: `tests/it/gateway.rs` (SQLite and Postgres), `scripts/mlflow-playground-smoke.py`.
