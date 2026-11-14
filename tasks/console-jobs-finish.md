# Finish the Jobs screens (branch task/console-jobs, already started)

You are on task/console-jobs. `git merge main` first. The server now gives you what you listed as gaps:
1. `GET /schedules` returns `owner` (user:<id>), `definition` ({kind:"sql",sql} | {kind:"job",script} | {kind:"maintenance"}), `created_ms`.
   Use owner for "Run as" and definition for the Tasks tab (remove the "stored securely" notice).
2. `POST /schedules/{id}/run` (202; 409 if one is already waiting) is "Run now". Replace the re-submit workaround; a 409 is a toast.
3. Runs have `launched` ("scheduler" | "manual") and `schedule_id`. A job's last-5 dots, duration chart and runs table come from
   `GET /runs` filtered client-side by schedule_id. Remove the guessing from on_behalf_of.
4. "Run as" and "By" show a person's name via the same Principal component the catalog uses, on Jobs, Job detail and Run.
5. Run page: for a job the SERVER wrote (its script starts with "# Brings one file in") show a plain summary (what, which file, which table,
   rows) and put the script behind "Show script"; keep the script for jobs a person wrote. A run with a schedule_id links its breadcrumb to
   /jobs/<schedule_id>.
Tags and description stay "—" (no API yet). Unit tests for the mapping, update docs-site/docs/console/jobs.md. Run `scripts/e2e-run.sh` ONCE at the end.
