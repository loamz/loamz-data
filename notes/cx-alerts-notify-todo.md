# cx-alerts-notify todo

- [x] 1. Notifier: `Notify::send(app, kind, target, payload)` for `webhook` (existing private-address checks, secret reference from the vault) and `email` (SMTP URL from the settings reference `LOAMZ_DATA_SMTP_URL_REF`; a fake mail server in tests, `lettre` or hand-rolled SMTP, your choice, open-source crate), with retry and the alert-row bookkeeping of lifecycle moved onto it.
- [x] 2. Alerts: table, service (create, update, delete, pause, resume, check now, history), routes of the proposal, firing from the schedule worker's tick (a new task kind or its own loop in `work_forever`), ownership and sharing rules, rights rechecked at each check, pause on lost access.
- [x] 3. State-change notifications only (ok to triggered); history rows with value and verdict.
- [x] 4. Tests: condition operators, state change notification once, lost access pauses, webhook private address refused, email sent to the fake server.
- [x] 5. Spec, verification, and handoff document `notes/cx-alerts-notify-handoff.md` with WIRE list.
