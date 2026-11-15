-- AI gateway usage and budgets (proposal 0015). Every call through the gateway leaves a trace in MLflow; a rollup copies the few facts we need (who,
-- which endpoint, tokens, cost, how long) into `gateway_calls`, once per trace, so usage, the call list and budgets never ask MLflow again.
CREATE TABLE gateway_calls (
    workspace_id  TEXT NOT NULL,
    trace_id      TEXT NOT NULL,
    person        TEXT NOT NULL,
    endpoint_id   TEXT NOT NULL,
    endpoint      TEXT NOT NULL,
    at_ms         BIGINT NOT NULL,
    input_tokens  BIGINT NOT NULL,
    output_tokens BIGINT NOT NULL,
    cost_microusd BIGINT NOT NULL,
    latency_ms    BIGINT NOT NULL,
    status        TEXT NOT NULL,
    PRIMARY KEY (workspace_id, trace_id)
);
CREATE INDEX gateway_calls_time ON gateway_calls (workspace_id, at_ms);
CREATE INDEX gateway_calls_person ON gateway_calls (workspace_id, person, at_ms);

-- A budget over a window: of the workspace, of one person (target `user:<id>`) or of one endpoint (target its MLflow id). `reject` refuses calls once the
-- spend of the window reaches the amount; `alert` only says so once per window.
CREATE TABLE gateway_budgets (
    id               TEXT PRIMARY KEY,
    workspace_id     TEXT NOT NULL,
    scope            TEXT NOT NULL,
    target           TEXT NOT NULL,
    amount_microusd  BIGINT NOT NULL,
    period           TEXT NOT NULL,
    action           TEXT NOT NULL,
    created_by       TEXT NOT NULL,
    created_ms       BIGINT NOT NULL,
    alerted_window_ms BIGINT NOT NULL
);
CREATE INDEX gateway_budgets_workspace ON gateway_budgets (workspace_id);
