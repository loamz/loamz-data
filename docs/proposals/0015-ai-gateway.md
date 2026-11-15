# 0015: AI Gateway and Playground

Status: proposed 15 Nov 2026. Owner: the lead. Wave 1 of [the platform map](../product/platform-map.md); follows [integrating a tool](../process/integrating-a-tool.md).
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
5. **Playground** (console page of ours, not the framed one): pick an endpoint you may use, chat, see tokens and cost and the trace link; tools from the functions
   you may EXECUTE (one place for "call it as me"); compare two endpoints side by side.
6. **The framed gateway pages** (`#/gateway`, endpoints, usage) are shown to workspace admins only; the Playground and the usage view are for everyone with a grant.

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
