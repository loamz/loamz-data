-- Serverless compute (a provider's endpoint this server called) is gone: compute is a machine that connects out. Its targets go
-- the way a removed one does: what waited or ran on them fails, and their run tokens, catalog limits and BI choices go with them.
UPDATE runs SET state = 'failed', error = 'the compute was removed',
       finished_ms = CASE WHEN started_ms > created_ms THEN started_ms ELSE created_ms END
 WHERE state IN ('queued', 'running')
   AND target_id IN (SELECT id FROM compute_targets WHERE kind = 'serverless');
DELETE FROM run_tokens
 WHERE run_id IN (SELECT id FROM runs WHERE target_id IN (SELECT id FROM compute_targets WHERE kind = 'serverless'));
DELETE FROM catalog_compute WHERE target_id IN (SELECT id FROM compute_targets WHERE kind = 'serverless');
DELETE FROM compute_choices WHERE target_id IN (SELECT id FROM compute_targets WHERE kind = 'serverless');
DELETE FROM compute_targets WHERE kind = 'serverless';
-- Only a serverless target had an endpoint.
ALTER TABLE compute_targets DROP COLUMN endpoint;
