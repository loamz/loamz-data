# Wiring

Which service talks to which, with what credential, and what happens when it is down. `scripts/wiring-check.py` checks this page against
the code, the deploy repo and the running development stack.

| From | To | For | Credential (where it lives) | If it is down |
|---|---|---|---|---|
| Browser | Keycloak | sign-in (code + PKCE), sign-out | none; public client `loamz-data` | nobody can sign in |
| Browser | Data server | the API, with the person's token | the person's token (kept per site) | console shows "could not reach the server" |
| Data server | Keycloak | check every token (keys from the issuer); trade a sign-in code for tokens; look up people and make organizations | client `loamz-data-directory`, its secret in OpenBao `loamz-data/directory` | existing tokens still checked from cached keys; no new sign-ins, no new people |
| Data server | OpenBao | read every secret it needs at start | AppRole (production) or a token file (development) | the server does not start |
| Data server | Postgres (SQLite in development) | catalogs, grants, audit, runs | `LOAMZ_DATA_DATABASE_URL` | server not ready |
| Data server | the bucket | table and volume bytes; mints per-run credentials by STS | key in OpenBao `loamz-data/bucket` | reads and writes fail; tables stay readable straight from the bucket |
| Data server | MLflow | the gateway forwards allowed calls | none: MLflow listens on this computer only | MLflow calls answer 503 |
| Data server | Modal (serverless SQL) | statements over data classified normal | token, by reference in OpenBao | serverless compute refuses work |
| Runner (a machine) | Data server | connects out, leases work, reports | its agent secret (shown once, hash kept) | no work runs there |
| Runner | the bucket | only through two narrow doors, with a lease's credentials | leased, folder-scoped, expires | the run fails |
| Loamz Agents | Data server | acts for a person | token exchange; client `loamz-agents` in Keycloak | agents cannot act |
| People | OpenBao console | operators read secrets | Keycloak sign-in, client `loamz-openbao` | use the recovery path in `loamz-deploy` |
| Postgres | the bucket | continuous backup (WAL) | backup key | no point-in-time restore |

## Development and production differ here

| | Development | Production |
|---|---|---|
| Keycloak | port 8082, its own embedded store | behind the auth domain, in Postgres |
| OpenBao | dev mode, one well-known token | unsealed by three shares, AppRole login |
| Bucket | RustFS on 9000, STS on the same port | the customer's own bucket or R2 |
| MLflow | port 5100, SQLite file, started by `scripts/dev.sh` | loopback port 5000, its own Postgres database, weekly `mlflow gc` |
| Database | SQLite file under `.dev/` | Postgres |
| Sign-in | `localhost:5180` only (Keycloak allows that one address) | `data.loamz.com` and one site per workspace through the relay |
| Runner | not root: memory and process limits are not enforced | root with cgroups, limits enforced |

When a migration changes, `scripts/dev.sh` sets the old development database aside and starts a new one, because the first migration is
edited in place until the first release.
