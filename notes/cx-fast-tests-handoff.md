# Fast tests

## What changed

- The in-process test runner now reuses signed JWTs for exactly equal fixture identities. Forged tokens and the wrong-audience and wrong-issuer cases still exercise the real verifier.
- Each integration case still gets its own database. SQLite copies its schema on tmpfs. Both backends prepare their template once per process. PostgreSQL publishes a new template after migrating it. Servers skip the redundant migration validation on a fresh clone.
- The BI routing test submits two queries without waiting for results. Previously it waited 30 seconds per query although the fixture never completes either query. The location test uses a private S3 denial and asserts it was reached, preserving the failed-drop coverage. The live RustFS credential checks remain in the suite.
- The large knowledge outline and MLflow quota fixtures each seed the same number of rows in one portable SQL statement. Upload concurrency tests wait for the body to be read and check that the reservation exists. Alert tests use the agent's real queue notification and the mail acknowledgement. Pagination seeds distinct timestamps.
- The SQLite stage runs the default workspace tests. The second stage runs all opt-in integration cases, including PostgreSQL and the existing live cases. Previously it also reran the default server integration cases. No tests were deleted and `tests/it/isolation.rs` was left intact.
- Libtest times individual cases and reports the ten slowest completed cases on a failure or timeout. The report identifies cases still running when the log stops. The 120-second execution budget starts after the shared lock is acquired. Process-per-test mode would repeat process-wide fixture setup, and nextest would require a separate doc-test invocation. [Nextest process model](https://www.nexte.st/docs/design/why-process-per-test/)

## Fixture setup measurements

Times are wall-clock milliseconds. Warm rows use 12 serial samples on local services, except JWT calls, which are averaged over 1,000 calls. The first database includes preparing its template. The warm PostgreSQL fixture includes the admin connection, creating a database and opening the test pool. PostgreSQL storage and filesystem contention varied between samples.

| Setup | Before (ms) | After (ms) |
| --- | ---: | ---: |
| Generate two RSA test keys and sign the first token | 282.962 | 442.630 |
| Warm token for the same identity | 1.095 | 0.001 |
| First SQLite database | 45.076 | 24.007 |
| Warm SQLite clone and open | 3.468 | 2.477 |
| SQLite server after opening its database | 19.324 | 15.277 |
| First PostgreSQL database | 2652.588 | 1204.047 |
| Warm PostgreSQL clone and open | 119.588 | 292.152 |
| PostgreSQL server after opening its database | 43.053 | 14.594 |
| Fake MLflow startup | 11.925 | 12.350 |

The removed migration validation cost 1.056 ms on SQLite and 5.957 ms on PostgreSQL in the baseline sample. A separate probe measured the PostgreSQL `CREATE DATABASE ... TEMPLATE` statement alone at 164.014 ms after the change. The warm PostgreSQL clone did not get faster in this measurement. Fake MLflow instances retain separate mutable state.
