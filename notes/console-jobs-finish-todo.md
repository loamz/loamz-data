# console-jobs-finish todo

- [x] Wire GET /schedules owner and definition into Jobs list and Job detail Tasks tab
- [x] Wire POST /schedules/{id}/run (202 / 409 toast) for Run now
- [x] Wire Run launched and schedule_id into last-5 dots, duration chart, and runs table
- [x] Use Principal component for "Run as" and "By" on Jobs, Job detail, and Run
- [x] Implement Run page server import job summary and script toggle, plus breadcrumb link
- [x] Ensure tags and description display "—"
- [x] Unit tests for mapping in web/src/units.test.ts
- [x] Update docs-site/docs/console/jobs.md
- [x] Commit changes
- [x] Run the e2e ONCE at the end
- [x] Verify once at the end with scripts/full-check.sh --quick and output ~/.cache/loamz/reports/<commit>.txt whole
