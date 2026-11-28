# SQL Editor Console

The SQL editor is **SQL Lab** (powered by Apache Superset and embedded inside the console). Every statement still runs on the Loamz Data server as the signed-in user.

---

## Running Queries

1. Open **SQL editor** under **BI** in the workspace sidebar (or click **Open in SQL** on any table in the Catalog to open a new tab with `SELECT * FROM <catalog.schema.table> LIMIT 100`).
2. Choose your execution target using the **compute picker** button in the SQL Lab toolbar.
3. Select a catalog and schema in the left browser, or qualify tables using `catalog.schema.table` syntax.
4. Type your SQL statement and click **Run** (or press `Cmd+Enter` / `Ctrl+Enter`) to execute.

---

## Tabs, Saved Queries & History

SQL Lab provides multi-tab query editing, saved queries, query history, and chart creation from query results. Every executed statement is audited by the Data server with requester, target compute, and timing details.

---

## Alerts

Alerts run query conditions on a schedule and notify you when specific criteria are met:
- **Condition Builder**: Set thresholds on column values (e.g. `count > 100`, `<=`, `==`, `!=`) or check row presence (`has rows`, `has no rows`).
- **Cadence & Schedule**: Configure cron expressions or interval-based cadences with plain English schedule translations.
- **Notification Channels**: Deliver alerts to webhook endpoints or email distribution lists on state transitions.
- **Evaluation & History**: Run immediate evaluations with "Run now" to view verdicts and result rows, backed by durable execution history.
