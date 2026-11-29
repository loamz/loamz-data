# Pipelines v3: walk it like a data engineer, then redesign (Antigravity, live with the owner)
The owner's verdict on v2: "it changed a bit, I still don't like it. You did not browse like a user: once I am inside a page there is no way back, I had to click Pipelines in the sidebar again." Fixing single issues is not the job. The job is to **use the product the way a data engineer does, page by page, and redesign what is clumsy**, with Databricks Jobs & Pipelines (screenshots in `~/personal/` and the owner's last messages) as the bar.

## Method (do this, in this order, and write what you find)
1. **Walk, do not read code.** Open `http://localhost:5180` signed in as ana. For each journey below, do it with the mouse only, starting from the sidebar, never typing a URL. Take a screenshot at every step. Write each stumble in `notes/ag-pipelines-v3-walk.md` as "step, what I expected, what happened".
2. **Compare with Databricks** for the same step (what is on screen, what is one click away, what the empty and failed states say).
3. **Redesign the page** (layout and flow, not only colours), then **walk the journey again** and tick it off. Only then commit.
4. Test at the end: `tsc`, `vitest`, one Playwright pass of the journeys.

## Rules every page must pass (check each page against this list)
- You can always go back: a Back/breadcrumb to the list you came from, the browser Back button returns to the same filter and scroll, and the sidebar item stays highlighted.
- The page name appears once. One primary action, top right, in the accent colour; everything else is quiet.
- Empty, loading, error and "starting" states are designed, not blank; an error says what to do.
- Dense but calm: table rows 40 px, no card inside a card, no more than one chart per screen, nothing that wraps awkwardly at 1280 px and at a phone width.
- Every number has a unit and a time (`3.9 s`, `27 min ago` with the exact time on hover); ids are short and copyable; nothing shows an engine's raw string (`manual__2026-11-29T06:50:30+00:00`).
- Every row and every square is clickable where it names something, and says so on hover (cursor, underline or tooltip).

## Journeys (each one: how many clicks, what must be on screen)
**J1. "Last night's pipeline failed. Why?"** Sidebar Pipelines → list: failed ones are visible without opening anything (recent-run dots, last run state, filter "Failed") → click it → Runs: the failed run is obvious → click the red square → the failed step's run: error text, the SQL, the log, **Retry step** and **Repair/rerun from here** → back. Target: 4 clicks to the error message.
**J2. "Make a pipeline."** New → pick Ingestion / ETL / Job → a form that is one screen (name, where it lives, steps, schedule) → Create lands in the **Tasks** editor of the new pipeline, not on a list. A new pipeline is `starting` for seconds: say so.
**J3. "Change a step and run it."** Open → **Tasks** (one tab: the graph with an Add-task palette, click a step to edit it in a side panel; "as code" JSON is a toggle there, not a separate tab) → edit SQL → Save → Run now (parameters dialog only if it has any) → watch the new run appear at the right end of the grid without reloading.
**J4. "Run it for last week."** Backfill dialog: range, what to do about days that already ran, a count ("7 runs") before you confirm.
**J5. "Stop it / hand it over."** Pause/Resume on the list row and the page, owner and Run as visible, Permissions tab, Audit tab says who changed what.
**J6. "Is the platform healthy?"** The list top: counts (running, failed in 24 h) and a failed-only filter.

## What I saw today (from screenshots; fix these and everything like them)
List: no recent-run dots (the server now sends `recent_runs`, the newest five states, newest first: draw them like Databricks: five small dots); two rows named `daily` look identical (show the schema path under every name, not only some); the Type column says Job for a one-step pipeline (fine) but gives no filter by Failed; no summary above the table; the "Create new" cards take 70 px of every visit (collapsed by default after first use).
Detail: the Runs chart draws 3 bars in a 900 px box (bars need a sensible width, newest at the right edge, the empty space on the left; with 30 runs it fills); run history rows show the engine's run string (`manual__2026-…`) and a raw id: show start time, short run number, launched by, duration, status, error (first line), params; the tab list is Runs, Graph, Definition, Permissions, Audit, where Databricks has Runs and Tasks: merge Graph and Definition into Tasks; the Definition tab is a raw JSON box with empty-field noise and an out-of-date help text (it forgets `check` and `ingest`).
Navigation: the Back arrow exists now, but check the browser Back button, deep links, and that Pipelines stays highlighted on every detail page.

## Server help you can ask for (the lead does these, say what you need)
`recent_runs` is in the list (done). Possible next: failed-in-24 h counts, "repair from failed step", run logs for a step in one call, tags and favourites. Anything the API cannot do: write it in `notes/ag-ui-needs.md`, do not fake it.
