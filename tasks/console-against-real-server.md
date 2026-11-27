# Make the new console pages work against the real server (branch task/console-real)

Read `tasks/README.md` first. Console only (`web/`); a server change goes in a note for the lead.

The Alerts, Pipelines, Quality and Lineage pages were built against mock data, now deleted. They have not been checked against the server.
The contract is `specs/data/v1/openapi.yaml` and the server code; where they differ from `web/src/api.ts`, the server wins.

## Known broken: Alerts
- Create and update send `cadence_kind` and `cadence`. The server takes exactly one of `cron` or `interval_seconds`.
- "Run now" expects `{verdict, value}`. `POST …/alerts/{id}/check` returns the alert (`last_state`, `last_value`, `last_error`, `last_checked_ms`).
- Pause and resume answer 204 with no body.
- Only the owner may change, run or resume an alert (others get 404). An admin may only pause or delete. Hide what the caller may not do.
- For someone who may not read the data, `redacted` is true and `sql`, `condition`, `last_*` are absent. `notify` is absent for everyone but the
  owner. The pages must not crash on that: show name and state.
- A webhook reference is `webhooks/<workspace id>/<name>#<key>`; notify is email or webhook, not both.

## Then check, page by page
Run `scripts/dev.sh`, sign in as ana, and use every action on Alerts, Pipelines (list, detail, runs), a table's Quality and Lineage tabs, once.
Fix each mismatch. Check Alerts again as bob, who is not the owner.

## Done means
`pnpm exec tsc --noEmit` and `pnpm test` pass; a table in `notes/console-real-handoff.md` lists every action, whether it worked in the browser,
and everything you could not check. A page that could not be made to work is listed as broken, not as done.
