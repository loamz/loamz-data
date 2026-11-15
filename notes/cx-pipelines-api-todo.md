# cx-pipelines-api todo

- [x] Overview service: Airflow client at `app.airflow_url` with `door::token_for`, mapping Airflow responses to addendum contract shapes, joining `pipeline_step_runs` for `loamz_run_id`, restricting to `service::access`
- [x] Routes: list, runs, trigger (409 when paused), cancel, retry step (clear task instance and downstream), pause, resume, update GET /pipelines/{id} with schedule/paused/owner; SELECT for reads, EXECUTE for writes; audited
- [x] Triggering as the API (for Agents): `POST .../runs` works with an agent's token pair (person's rights AND agent's)
- [x] Tests with fake Airflow (axum server in test) and one ignored test with real Airflow; verify with `cargo test --workspace --test it -- pipelines_overview::`
- [x] OpenAPI spec updated in `specs/data/v1/openapi.yaml` and verified with `the_routes_and_the_spec_agree` test
- [ ] Verification and handoff document `notes/cx-pipelines-api-handoff.md`
