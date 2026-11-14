# Finish "functions as agent tools" (branch task/functions, already started: commits 161b5240, b408bc4f, afd8f83c)

Proposal docs/proposals/0008-ai-phase.md amendment 6 is final. Your three commits give you validation and SQL binding, storage of definitions
(table `function_defs`), and creating a function with a `definition`. Build ALL the rest:
1. `GET /workspaces/{ws}/functions`: the functions the caller can see AND holds EXECUTE on, as tool schemas
   `{name: "catalog.schema.name", description, input_schema (JSON Schema)}`, max 200.
2. `POST /workspaces/{ws}/functions/{id}/call` `{arguments, wait_s}`: SQL functions bind arguments as typed literals and go through the SAME guarded
   statement path as `/sql/statements`, as the caller; Python functions run as a job (arguments at `/workspace/args.json`, reads from the definition checked against
   the caller's rights; the result is the LAST stdout line, one JSON value, max 4 MiB).
3. Invoker rights only: EXECUTE on the function AND the caller's own access to all data; the owner's rights are never used; an agent acting for a person
   gets what both may do. Hidden is 404.
4. Limits: 60 s, 1 GiB memory, 4 MiB output, 1 GiB scratch, arguments at most 64 KiB, 8 concurrent calls per caller. Audit `function.call` in the same
   unit of work as the run, with argument NAMES only, never values.
5. Tests in `server/server/tests/it/functions.rs` (SQLite and PostgreSQL): hidden function, no EXECUTE, a SQL function reading a table the caller cannot
   (refused as the caller), injection attempts in arguments, Python result too large, the concurrency cap, an owner without data rights cannot call, the audit holds no values.
6. A smoke step in `scripts/compute-smoke.py` that lists and calls one SQL and one Python function; OpenAPI; `python3 docs-site/gen_api.py`; docs-site;
   `docs/product/requirements.md`.
Run the integration tests with `LOAMZ_TEST_POSTGRES_URL=postgres://data:data-dev-only@127.0.0.1:55434/data` (needs loopback network access: if the sandbox refuses,
say so at the top of your todo file and stop). Finish with `scripts/full-check.sh` (the full mode).
