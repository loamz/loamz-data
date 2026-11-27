# Codex: close the security holes in alerts and quality checks

Run: `git -C ~/personal/agent-framework/loamz-data worktree add ../loamz-data-cx-alerts-security -b task/cx-alerts-security track/data` and work only there. One cargo build at a time. Finish all items before reporting.

Files you own: `server/server/src/work/alerts/`, `server/server/src/compute/pipelines/quality.rs`, `server/server/tests/it/{alerts,quality}.rs`, and for item 5 `check_webhook` in `governance/lifecycle/service.rs`.

## Fix (each with a test that fails before the fix)
1. A workspace admin can change another person's alert SQL and run it with `check`; it runs with the **owner's** data rights and the admin reads the value. Only the owner may change `sql`, `condition`, `notify`, `shared` or call `check`. An admin may only pause or delete.
2. A shared alert shows `sql`, `value` and history computed with the owner's rights. Show them only to the owner, or to a caller who can SELECT every table the query reads, checked now. Others see name and state.
3. Email recipients and the alert name go unescaped into SMTP commands and headers. Reject control characters and invalid addresses.
4. SMTP is hand-written, plain text, and sends the password without TLS. Use the `lettre` crate with TLS required. Remove the `LOAMZ_DATA_SMTP_URL` environment fallback and the literal-URL form: the URL comes only from the vault, resolved through `kernel/settings.rs`.
5. A webhook reference may name **any** vault secret (alerts and schedules). Accept only paths under `webhooks/<workspace id>/`.
6. `GET /tables/{id}/quality` returns every pipeline's check naming that table, with its SQL and values, to anyone who can SELECT the table. Return a check only if the caller may see that pipeline and SELECT every table in the check's SQL.

## Done means
`scripts/full-check.sh --quick` passes (SQLite and PostgreSQL). Commit on your branch. Do not merge or push. Report what you ran, its output, and anything you did not verify.
