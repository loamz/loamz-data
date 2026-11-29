DELETE FROM tasks WHERE kind = 'schedule.run';
DROP TABLE schedule_alerts;
DROP TABLE ingest_seen;
DROP TABLE schedules;
ALTER TABLE tasks DROP COLUMN alert_ref;
-- The unique column cannot be dropped in place on SQLite. Clear its old links and leave it unused.
UPDATE runs SET schedule_task_id = NULL WHERE schedule_task_id IS NOT NULL;
