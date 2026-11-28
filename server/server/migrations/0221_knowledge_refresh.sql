-- When a knowledge base is indexed again by itself: `refresh` is `manual` or `on_change` (kept beside the definition so the check can find the
-- ones due), when it is next looked at, when it last was, and what the person is told about the last look (empty when all is well).
ALTER TABLE kb_defs ADD COLUMN refresh TEXT NOT NULL DEFAULT 'manual';
ALTER TABLE kb_defs ADD COLUMN next_check_ms BIGINT NOT NULL DEFAULT 0;
ALTER TABLE kb_defs ADD COLUMN checked_ms BIGINT NOT NULL DEFAULT 0;
ALTER TABLE kb_defs ADD COLUMN check_note TEXT NOT NULL DEFAULT '';
CREATE INDEX kb_defs_check ON kb_defs (refresh, next_check_ms);

-- A run made by the check (not by a person asking) is counted against the hourly cap; the files it left out (a JSON list) are said to the person and
-- remembered with their hashes so a file that cannot be read is not mistaken for a change; the table versions it read (a JSON object) say what a
-- table looked like when it was indexed.
ALTER TABLE kb_index_runs ADD COLUMN auto BIGINT NOT NULL DEFAULT 0;
ALTER TABLE kb_index_runs ADD COLUMN left_out TEXT NOT NULL DEFAULT '[]';
ALTER TABLE kb_index_runs ADD COLUMN marks TEXT NOT NULL DEFAULT '{}';
