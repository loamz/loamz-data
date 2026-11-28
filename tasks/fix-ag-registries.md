# Fix before merge: skills and MCP registries (branch task/ag-agents-registries, same worktree)

Review of `31499218`. Route allowlist and role sync (`native.rs`) are correct. Three things block the merge. Commit after each; short subjects, no trailers.

1. **Audit.** The brief said every change is audited. Today only delete (a `Uow`) and the catalog create are. Version create (JSON and multipart), update, alias
   set/delete, tag set/delete, and MCP server/version/endpoint create/update/delete write nothing. Prompts do it (`registry.rs`, `audit::record(... "mlflow.version.create" ...)`):
   do the same for every mutating op of both registries, naming the object, version and alias, and add the audit row to the tests' assertions.
2. **A written skill version is never changed.** `SkillVersionUpdate` and `SkillVersionDelete` are forwarded with MODIFY. A skill is instructions to a model; changing a
   version in place steers every agent that pinned it. Remove both routes from `skill_route` (404); a new version is the only way to change a skill, and deleting a version
   needs MANAGE and its own audit entry (keep `SkillVersionDelete` only if MANAGE, otherwise drop it). Same question for MCP server versions: update must not change the
   endpoint address or tools of a written version; allow only description and tags, or drop it. Test each as 404 or refused.
3. **Credentials and fetching are denylists of key names.** `reject_credentials` and `reject_fetch` match guessed names; MLflow's real fields are what matters. Read
   `mlflow/server/mcp_server_api.py` and `skill_registry_api.py` request models, list every field that can hold a secret (env vars, headers on remotes, auth config,
   `server.json` envelope) or a URL MLflow may use, and refuse by the real schema (reject unknown fields, refuse the secret-bearing ones). Say what you found in the handoff.
   Apply `reject_credentials` to skill requests too (a skill body is text; at least refuse fields named like credentials in metadata).
4. Also add the job-token test (`Scope`) on both kinds that you listed as unchecked, and run the live click-through of `#/skills` and `#/mcp-registry` on your own
   stack, not the dev one.

Done means: `scripts/full-check.sh --quick` after `git merge main`, update `notes/ag-agents-registries-handoff.md`. Do not merge or push.
