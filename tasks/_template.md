# <Task name> (branch task/<name>)

Copy this to `tasks/<name>.md`. The agent is started with one line: `Do tasks/<name>.md.` The standing rules are in `tasks/README.md`; do not repeat them.

## Goal
One paragraph: what a person can do afterwards that they could not before.

## Contract (final, do not redesign)
- Proposal: `docs/proposals/00NN-<tool>.md` (sections to read).
- API: the OpenAPI paths in `specs/data/v1/openapi.yaml` that exist or are added by the lead.
- Wireframes or screenshots: link or paste.
- Definition schema, names, limits.

## You own these paths (nobody else edits them in this wave)
- `web/src/screens/...`, `web/src/components/...`

## Deliverables (one `- [ ]` each in `notes/<name>-todo.md`)
1. ...
2. ...

## Out of scope
What looks related but is another task's.

## Done when
- The cheapest checks that prove it (see `docs/process/workflow.md`): focused tests, then `scripts/full-check.sh --quick`; the browser test only if this is a screen.
- A browser step or test that fails without your change.
- `notes/<name>-handoff.md` from `tasks/HANDOFF.template.md`.
