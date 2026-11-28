# Feature store handoff

- **Changed:** Feature views, governed historical and materialization jobs, online reads, lineage, console and API documentation are on this branch. Historical joins query Feast separately for each view’s own keys, then join each result to the training rows. The job gets the output count from the create statement.
- **Decisions:** Keep `feature_views` in the serving endpoint definition: an endpoint must explicitly name the views its model depends on for authorization and lineage, and the serving definition is the existing place for those dependencies. The field does not fetch or join features for the model.
- **Known limitations:** Online latency below is a local debug measurement, not a service guarantee. The gVisor smoke ran rootless, so memory and process limits were not enforced by gVisor in this run.
- **Checks:** Focused feature tests: 10 passed on SQLite and Postgres; serving lineage: 2 passed; API route/spec: 1 passed; layering: 6 passed; online connection unit tests: 2 passed. The smoke uses the separate Feast root filesystem, a real runner and gVisor, and a private server and databases.

## Feature smoke

```text
  sandbox filesystem /home/ravikumar/.cache/loamz/rootfs-features: 0.68.0 (Feast)
  source tables in ml.fs: 1498 events, 600 orders; 306 training rows
  the agent connected out and the compute is online (gVisor)
  feature views ml.fs.user_stats (ttl 48 h) and ml.fs.shop_spend (two keys, no ttl), both online
  point-in-time join (Feast in the sandbox) into ml.fs.training: succeeded in 6.2 s: {"rows": 306, "table": "ml.fs.training"}
  checked all 306 rows: no value from after a row's time, ttl kept, equal timestamps included, duplicate and keyless rows kept (225 rows have user_stats, 81 have none; 283 rows had later events that were not used)
  materialize ml.fs.user_stats: succeeded in 5.1 s: {"rows": 31, "source_rows": 1498, "view": "user_stats"}
  materialize ml.fs.shop_spend: succeeded in 6.5 s: {"rows": 60, "source_rows": 600, "view": "shop_spend"}
  online user_stats for 32 users matches the newest events (28 with values; user 900 is older than the ttl and 999 unknown: null)
  online shop_spend (two keys) for 60 pairs matches the newest orders
  the customer's database holds one table, loamz_features.online
  /features/online, 100 keys, 200 calls one after another over loopback: p50 7.8 ms, p95 10.9 ms (debug build of the server)
  history: 2 jobs; lineage: connection:features_pg -> ml.fs.user_stats, ml.fs.events -> ml.fs.user_stats, ml.fs.user_stats -> ml.fs.training
  materialize over TLS through the egress door: succeeded in 5.1 s: {"rows": 31, "source_rows": 1498, "view": "tls_pg_view"}
  over TLS: the online values match and PostgreSQL says the server's connection is encrypted (verified against the connection's CA, by name)
  a certificate from an unknown authority is refused: 503 the online store is not reachable: the connection failed (check the address, the password and TLS)
  a certificate for another name is refused: 503 the online store is not reachable: the connection failed (check the address, the password and TLS)
  bob (a member with no grant) got 404 from all 10 routes and an empty list
  dropping user_stats removed its online values (the 60 rows of shop_spend stay)
  the password of the online store is in neither the server's log nor the agent's
SMOKE PASS
```

## Quick check

```text
loamz-data full-check 2026-11-28T13:43:50Z
tree: task/lead-features ef852898
mode: quick
fmt                    exit 0      1s
clippy                 exit 0     34s
services               exit 0      0s
test-clean             exit 0      4s
build-tests            exit 0     79s
test-sqlite            exit 0    119s
  tests: 477 passed, 0 failed, 235 ignored (5.31s in completed suites)
test-postgres          exit 0     55s
  tests: 218 passed, 0 failed, 0 ignored (51.66s in completed suites)
web                    exit 0     10s
result: PASS  (full output: /dev/shm/tmp.vX5GyQp1Zc)
```

The full-check report covers commit `ef852898`; this handoff commit only records its results. The full smoke mode was not run; the required dedicated feature smoke is recorded above. The SQLite stage included a fresh instrumentation build and took 119 seconds.
