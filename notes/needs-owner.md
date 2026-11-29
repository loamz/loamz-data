# Needs your decision (2026-11-29)

Everything else was done without asking. Answer by number.

1. **Let Agents act on workspace data?** A workflow's pipeline step (and an agent reading your data) answers "not found" until an admin adds
   `sp:loamz-agents` as a member of the workspace and gives it access to what it should reach. That is a permission change, so it was not made.
   Say yes and it will be added on the dev workspace and the step tested live.
2. **MFA for chat users too?** It is ready in `loamz-deploy` (`settle.py --mfa`, on by default) and applies to **every password sign-in in the
   realm**, chat users included. Google sign-ins rely on Google's own second step. Takes effect at the next deploy. OK, or only for admins?
3. **Remove the old schedules?** To have one place for scheduled work, pipelines first need file-arrival and webhook triggers, then
   `/schedules` and its jobs are deleted. Existing old jobs would be dropped, not migrated (nothing is deployed). OK to delete?
4. **Catalog tree: show empty groups again?** This morning's restyle hides empty groups, which also removed the only place the tree showed the
   MLflow tracking address. Restore it, or show the address on the MLflow page instead?
5. **Superset's logo** shows inside Analytics and SQL editor. Replace it with Loamz's mark, hide it, or leave it?
6. **Push?** Nothing has been pushed from `loamz-data` or `loamz-agents`. `loamz-deploy` also has uncommitted changes.
7. **Groq and NVIDIA keys** were not found (only the OpenAI key in `loamz-solutions/.env`). Where are they, if you want them tested?

8. **Turn on agent traces?** Built and off by default. To switch on for the dev workspace: name an MLflow experiment per workspace in
   `LOAMZ_AGENTS_DATA__TRACE_EXPERIMENTS` and give each person whose runs should export `MODIFY` on it (again a permission change). Prompt and
   answer text stay out unless `LOAMZ_AGENTS_DATA__TRACE_CONTENT` is also on. Not yet seen against a live MLflow.

## Left on the dev workspace
The workflow "Example: greet, approve, record" (waiting in Approvals), the tag `prod` on `platform_health`, and the two `ag_*` pipelines
Antigravity made. The Agents server on port 8000 runs with the OpenAI key in its environment.
