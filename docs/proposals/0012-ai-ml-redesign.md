> **Superseded**: the AI/ML sidebar is one MLflow item today and grows by [the platform map](../product/platform-map.md) (Playground, AI Gateway, Agents, Serving, Features, Knowledge). Kept for the Databricks notes.

# 0012: The AI/ML area, redesigned like Databricks'

Status: proposed 15 Nov. Owner: the lead. Builds on 0008 (AI phase), 0011 (MLflow in the console). Reference: the owner's Databricks screenshots (15 Nov).

## What Databricks does, and what we copy

- The **AI/ML sidebar group**: Playground, Agents, AI Gateway, Experiments, Features, Models, Serving.
- Every one is a **list in their own shell** (a title, tabs, a filter, a few quick filters such as Recent, Owned by me, All, and a table with a Created by and a Last modified column). Clicking a row **opens the object straight into the real tool** (MLflow's screens), with a small menu beside it (Runs, Models, Traces). There is no page of theirs in between.
- Every object page has **Permissions** at the top right.
- **Experiments** are split by kind in tabs: All, Agents, Machine learning, Forecasting.
- Empty states teach: a short explanation and the code to start.

## Our sidebar, AI/ML

| Item | What it is | When |
|---|---|---|
| Experiments | list with tabs All, Agents (GenAI), Machine learning; opens into MLflow with Runs / Models / Traces (training) or Overview / Traces / Evaluation runs (GenAI) | list redesign: stage 1 (opening is done) |
| Models | registered models (name, location `catalog.schema`, modified, owner, tags); opens into MLflow's model page | stage 2 |
| Prompts | the same for prompts | stage 2 |
| Functions | agent tools: functions with who may call them | exists; redesign in stage 3 |
| Agents | the Loamz Agents connection: which agents may act for people here, their tools | stage 3 |
| Playground | chat with an allowed model, with tools | later: needs the gateway |
| AI Gateway | model endpoints, usage, budgets | later: needs a decision on keys |
| Serving | model endpoints | later |
| Features | out for the beta |  |

## Rules that carry over

- Names, never ids. `catalog.schema.name`, a Location column, owners by name.
- What a person may not see is not in the list (404). Every list item has **Permissions** that opens the grants of the catalog object.
- The frame is read-only (0011). Anything that writes (create, delete, tag, alias) is a button of ours on the list or the object, using the gateway's own checks. MLflow's own write buttons are refused.
- Light or dark follows the console (done: the frame reads the console's theme).

Wireframes: [0012-wireframes.md](0012-wireframes.md).

## Stages

1. **Experiments list.** Tabs All / Agents / Machine learning (from MLflow's experiment kind tag), Recent / Owned by me / All, columns Name, Type, Created by, Last modified, a **Create experiment** button (a dialog: `catalog.schema.name`, kind), the empty state with the code. Row click opens as now.
2. **Models and Prompts.** The same list shape. A row opens MLflow's model or prompt page in the frame. Aliases: setting one is a button on the list row and on the frame's header (ours), since the frame cannot write. Remove our model and prompt detail pages. **Permissions** on every object.
3. **Functions and Agents.** A Functions list in the same shape; an Agents page that shows the Loamz Agents connection (0008) and its tools.
4. **Playground** and **Gateway / Serving**: only after we decide where provider keys live (OpenBao) and who may create endpoints.

Done when each stage's list opens, filters and creates in the browser test, and a person who may not see an object does not see it in the list.

## Open decisions for the owner

1. Is the beta AI/ML scope stages 1 to 3 (lists, opening into MLflow, Functions and Agents), with Playground and Gateway later?
2. Prompt aliases: a button of ours on the list row and the frame header, as above?
