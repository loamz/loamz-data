-- What a knowledge base's vectors are: how many numbers each has and which model made them (0 and '' until something is embedded), so an
-- endpoint whose model changed is noticed instead of mixing two kinds of vector. A run may ask to rebuild: every document again, from scratch.
ALTER TABLE kb_defs ADD COLUMN vector_size BIGINT NOT NULL DEFAULT 0;
ALTER TABLE kb_defs ADD COLUMN embedding_model TEXT NOT NULL DEFAULT '';
ALTER TABLE kb_index_runs ADD COLUMN rebuild BIGINT NOT NULL DEFAULT 0;
