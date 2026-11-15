-- Pipeline failed run alerts tracking to avoid duplicate notifications
CREATE TABLE IF NOT EXISTS pipeline_failed_alerts (
    run_id      TEXT PRIMARY KEY,
    pipeline_id TEXT NOT NULL,
    notified_ms BIGINT NOT NULL,
    FOREIGN KEY (pipeline_id) REFERENCES securables(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS pipeline_failed_alerts_pipeline ON pipeline_failed_alerts (pipeline_id);
