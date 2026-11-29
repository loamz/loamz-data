# Jobs and runs

A job runs a Python script on workspace compute. Open its run to inspect state, timing, logs and available output, subject to your current permissions.

For recurring or dependent work, use [Pipelines](pipelines.md). To keep taking up files from a volume folder, add an `ingest_files` step.

### Importing shared code (`python_path`)

A job can name folders of volumes to import from, so a script can use a shared package:

```json
{"file": {"volume": "<code volume>", "path": "etl/daily.py"},
 "python_path": [{"volume": "<code volume>", "path": "common"}],
 "output": "<results volume>"}
```

- Each folder goes on `PYTHONPATH` in the sandbox, in the order given, so `common/clean.py` is imported as `import clean` when the folder is `common`, and as `from common.clean import tidy` when the folder is the volume's root (an empty `path`).
- Needs READ on every volume. A volume the person cannot read is "not found", as for any input. At most 8 folders, with no `..` and no empty parts.
- Only the files under the named folders are fetched before the script starts (at most 200). A volume that is also an input is already there whole.
- The run's `spec.python_path` lists each folder as `{id, name, path, mounted}`.

### Secrets for jobs (`secrets`)

A pipeline that needs a database password or an API key asks for it by name, so the code never holds it:

```json
{"file": {"volume": "<code volume>", "path": "etl/daily.py"}, "secrets": ["pg_password"], "output": "<results volume>"}
```

- A workspace admin saves the secret in **Settings, Secrets for jobs** (`PUT /api/v1/workspaces/{ws}/run-secrets/{name}`, in their own session, never from an editor). It is write-only: kept in the vault, never shown again. Names are lower-case words, digits and underscores.
- In the job, `loamz.secret("pg_password")` is the value (it is the environment variable `LOAMZ_SECRET_PG_PASSWORD`). From the CLI: `loamz run file.py --secret pg_password`; `loamz secrets` lists the names.
- A name that does not exist is refused when the job is submitted. The run's record holds only the name; the value is read from the vault when the run starts, and the machine replaces it with `***` in the output it reports.
- Anyone who can run jobs in the workspace can name a secret (its code could print it to somewhere else, so give jobs only what the workspace's runners may use). At most 8 per job.

---

## Run history

The workspace run list shows SQL statements and jobs, including the runs created by pipeline steps. Open a run to inspect its inputs, result and logs if you have access.
