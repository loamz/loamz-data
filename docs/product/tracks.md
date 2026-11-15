# Tracks: one developer per vertical

A **track** is one feature area owned end to end by one developer (an agent session or a person): contract, server, runner or door if the area needs one, console, SDK, deploy, docs.
Tracks run in parallel in their own worktrees; they meet only at the written interfaces below. This replaces splitting work by layer: nobody waits for "the console agent" or "the backend agent".
Reference code for every pattern (pipelines, MLflow, the editor): [reference-implementations.md](../process/reference-implementations.md). How a tool is added: [integrating a tool](../process/integrating-a-tool.md); how branches avoid collisions: [parallel-work.md](../process/parallel-work.md).

| Track | Mission | Proposals | Brief |
|---|---|---|---|
| **T-AI** AI and Agents | People call models, chat in a Playground, and Loamz Agents works with Data as the person: tools, triggers, pipelines, traces. | 0015 (AI gateway), 0016 (agents and triggers) | `tasks/track-ai.md` |
| **T-BI** Dashboards, BI and alerts | People build charts and dashboards over governed data and get told when a number crosses a line. | 0019 (BI, alerts, quality: Dashboards and Alerts parts) | `tasks/track-bi.md` |
| **T-SERVE** Online serving and the feature store | A registered model becomes a callable endpoint with grants and scale to zero; features are defined once and served for training and inference. | 0017 (serving and features) | `tasks/track-serve.md` |
| **T-KNOW** Knowledge bases (RAG) | People turn folders and tables into knowledge that agents and humans search with the right strategy, and never see what they may not read. | 0018 (knowledge bases) | `tasks/track-know.md` |
| **T-DATA** Data paths: pipelines, quality, lineage, ingestion, notebooks | Data engineers move, check and trace data: pipelines they manage in our own pages, checks that stop bad data, lineage, connections to outside systems, notebooks. | 0014 (and its addendum), 0019 (data quality), 0020 (lineage, ingestion, notebooks) | `tasks/track-data.md` |
| **T-CORE** Core, Jobs and platform | The shell, Jobs, the shared door, the hardening of everything the other tracks add, and the platform pieces everyone needs (apps, discovery, cost, Git deploy, SSO). | the platform map; new proposals for wave D | `tasks/track-core.md` |

## Who takes which

Sized by what each developer can carry: Antigravity has the most limit and can run subagents, so it takes the most; Copilot takes a smaller, well-bounded track and the reviews.

| Developer | Tracks | How |
|---|---|---|
| **Antigravity** (most work) | **T-DATA** and **T-BI** (and, when one is done, **T-SERVE**'s console and features half) | One session per track. Inside a track it runs **subagents, one per work item** (each in its own worktree and branch, disjoint directories, see the track brief), and merges their branches into the track branch itself; it keeps the contract and the interfaces consistent. |
| **Codex** | **T-SERVE** (serving, runner relay, feature store) | Long self-contained server and runner path. |
| **Copilot** | **T-KNOW** (knowledge bases) and the reviews (`cp-review-doors`, then a review of each track's doors and runner changes) | Smaller steps: each work item of `T-KNOW` is a separate, self-contained request; start the next only when the last is committed. |
| **The lead** | **T-AI** (gateway door and key handling are security-sensitive) and **T-CORE** (shared door, wiring, integration) | Reviews every door, plug-in, key and runner change before merge. |

Any track can move to any developer; one developer can run two sessions. If a developer runs out of limit mid-track, the todo file (`notes/<item>-todo.md`) says exactly where to resume.

## Interfaces between tracks (so nobody blocks)

| From | To | What | Until it lands |
|---|---|---|---|
| T-CORE | all | the shared framed-tool door; wiring and migrations numbering | each track copies `compute/pipelines/door.rs` and the lead folds them |
| T-AI | T-KNOW | gateway embeddings (`/gateway/v1/embeddings`) | a fake deterministic embedding endpoint |
| T-AI | T-DATA | Agents start pipelines (`POST /pipelines/{id}/runs`) | T-DATA lands it first (small) |
| T-DATA | T-AI, T-SERVE | lineage edges recorded by `record(...)` | no edges for the new kinds yet |
| T-BI | T-DATA, T-CORE | the notifier (`work/alerts/notify.rs`) | lifecycle's webhook code stays |
| T-SERVE | T-DATA | the relay protocol for kernels | T-DATA builds kernels after it |
| T-KNOW | T-AI | the knowledge search tool for MCP | feature-gated, absent until then |

## Rules that hold in every track

Build mode (working feature, focused tests, hand-off; deep testing is a later hardening wave). Security-sensitive pieces (a door, an identity plug-in, a runner change, a key) are reviewed by the lead before merge, not built by someone else.
New server code in its own module folder; shared-file edits small and mechanical; one migration file per work item (numbers in the briefs); contract paths appended to the OpenAPI spec; contracts change only by a commit to the proposal first.
