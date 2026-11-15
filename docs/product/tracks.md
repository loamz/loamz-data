# Tracks: one developer per vertical

A **track** is one feature area owned end to end by one developer (an agent session or a person): contract, server, runner or door if the area needs one, console, SDK, deploy, docs.
Tracks run in parallel in their own worktrees; they meet only at the written interfaces below. This replaces splitting work by layer: nobody waits for "the console agent" or "the backend agent".
Reference code for every pattern (pipelines, MLflow, the editor): [reference-implementations.md](../process/reference-implementations.md). How a tool is added: [integrating a tool](../process/integrating-a-tool.md); how branches avoid collisions: [parallel-work.md](../process/parallel-work.md).

| Track | Mission | Proposals | Brief |
|---|---|---|---|
| **T-AI** AI and Agents | People call models, chat in a Playground, and Loamz Agents works with Data as the person: tools, triggers, pipelines, traces. | 0015 (AI gateway), 0016 (agents and triggers) | `tasks/track-ai.md` |
| **T-BI** Dashboards and BI | People build charts and dashboards over governed data, as themselves. | 0019 (Dashboards part) | `tasks/track-bi.md` |
| **T-SERVE** Online serving and the feature store | A registered model becomes a callable endpoint with grants and scale to zero; features are defined once and served for training and inference. | 0017 (serving and features) | `tasks/track-serve.md` |
| **T-KNOW** Knowledge bases (RAG) | People turn folders and tables into knowledge that agents and humans search with the right strategy, and never see what they may not read. | 0018 (knowledge bases) | `tasks/track-know.md` |
| **T-DATA** Data paths: pipelines, quality, lineage, ingestion, notebooks | Data engineers move, check and trace data: pipelines they manage in our own pages, checks that stop bad data, lineage, connections to outside systems, notebooks. | 0014 (and its addendum), 0019 (data quality), 0020 (lineage, ingestion, notebooks) | `tasks/track-data.md` |
| **T-CORE** Core, Jobs and platform | The shell, Jobs, the shared door, the hardening of everything the other tracks add, and the platform pieces everyone needs (apps, discovery, cost, Git deploy, SSO). | the platform map; new proposals for wave D | `tasks/track-core.md` |

## Who takes which

Sized by what each developer can carry: Antigravity has the most limit and can run subagents, so it runs two sessions; the lead keeps the integration-heavy tracks because they set the patterns the others copy.

| Developer | Gets | How |
|---|---|---|
| **Antigravity, session 1** | **T-DATA** (pipelines pages and API, quality, lineage, alerts and the shared notifier, connections, notebooks) | Subagents, one per work item, each in its own worktree. |
| **Antigravity, session 2** | the **console halves** of the AI tracks: `ag-gateway-pages`, `ag-agents-page`, `ag-serving-features-pages`, `ag-knowledge-pages` | Built against the contracts with mock layers (`?mock=1`), switched to the real routes as the server halves land. Subagents per page set. |
| **Codex** | **T-SERVE** (serving, the runner relay, the feature store: server and runner) | Long, self-contained path. |
| **Copilot** | **T-KNOW server half** (`cx-knowledge`) and the reviews (`cp-review-doors`, then each track's doors and runner changes) | Small steps, one work item per request; the todo and findings notes are the resume point. |
| **The lead** | **T-AI** (gateway door, MLflow sync, keys, usage and budgets, MCP, the Agents seams), **T-BI** (Superset: spike, plug-in, door, SQL driver, dashboards frame) and **T-CORE** (shared door, Jobs pages, wiring, integration) | I review every door, plug-in, key and runner change, and I take the integration-heavy work myself (the patterns the others copy). |

Any track can move to any developer; one developer can run two sessions. A todo file (`notes/<item>-todo.md`) always says where to resume.

## Interfaces between tracks (so nobody blocks)

| From | To | What | Until it lands |
|---|---|---|---|
| T-CORE | all | the shared framed-tool door; wiring and migrations numbering | each track copies `compute/pipelines/door.rs` and the lead folds them |
| T-AI | T-KNOW | gateway embeddings (`/gateway/v1/embeddings`) | a fake deterministic embedding endpoint |
| T-AI | T-DATA | Agents start pipelines (`POST /pipelines/{id}/runs`) | T-DATA lands it first (small) |
| T-DATA | T-AI, T-SERVE | lineage edges recorded by `record(...)` | no edges for the new kinds yet |
| T-DATA | T-CORE, T-AI | the notifier (`work/alerts/notify.rs`) | lifecycle's webhook code stays |
| T-SERVE | T-DATA | the relay protocol for kernels | T-DATA builds kernels after it |
| T-KNOW | T-AI | the knowledge search tool for MCP | feature-gated, absent until then |

## Rules that hold in every track

Build mode (working feature, focused tests, hand-off; deep testing is a later hardening wave). Security-sensitive pieces (a door, an identity plug-in, a runner change, a key) are reviewed by the lead before merge, not built by someone else.
New server code in its own module folder; shared-file edits small and mechanical; one migration file per work item (numbers in the briefs); contract paths appended to the OpenAPI spec; contracts change only by a commit to the proposal first.
