# 0018: Knowledge bases (RAG that is not only vectors)

Status: proposed 15 Nov 2026. Owner: Codex (module), the lead (contract, review), the Agents repo (strategies library), Antigravity (pages). Wave B.

Vector search is one way. Others: **keyword (BM25) plus vector hybrid**, **document-tree traversal** (Markdown and other documents with headings: the agent walks the outline and reads sections), **knowledge graph** (entities and relations extracted from text), and **SQL over tables** (structured retrieval). Loamz Agents has the retrieval pieces (`knowledge/{documents,enrichment,rag}`, `/api/v1/rag/*`); Data owns the governed sources and the grants.

## Object

Catalog kind `knowledge_base` (`catalog.schema.name`), definition table `kb_defs`:

```json
{
  "description": "Policies and contracts",
  "sources": [{"kind":"volume","path":"catalog.schema.volume/folder","globs":["**/*.md","**/*.pdf"]}, {"kind":"table","path":"catalog.schema.table","text_column":"body","id_column":"id"}],
  "embedding": "embedding-endpoint-name",
  "strategies": [{"kind":"hybrid","chunk":{"size":800,"overlap":100}}, {"kind":"tree"}, {"kind":"graph","extractor":"chat-endpoint-name"}],
  "refresh": {"mode":"manual"}
}
```
Embedding and extraction go through gateway endpoints (0015), as the person who indexes. Privileges: `CREATE_KNOWLEDGE_BASE`, SELECT (search), MODIFY (change sources, re-index), EXECUTE not used.

## Indexing (Codex)

`POST /api/v1/workspaces/{ws}/knowledge/{id}/index` → 202 run. A job (a script in the knowledge module, run in gVisor with `reads` on every source volume as the person) writes outputs as ordinary Iceberg tables in a schema of the same catalog named `<kb>_index`:
`chunks(chunk_id, source, path, section, text, embedding FLOAT[], tokens)`, `outline(source, path, node_id, parent_id, title, level, text_span)`, `graph_nodes(id, type, name, source_chunk)`, `graph_edges(src, rel, dst, source_chunk)`.
Hybrid retrieval uses DuckDB's `fts` and `vss` extensions over `chunks`. Incremental: unchanged files (by size and modified time) are skipped. Index state is in `kb_state(kb_id, source, path, hash, indexed_ms)`.

## Retrieval (Codex)

`POST /api/v1/workspaces/{ws}/knowledge/{id}/search` `{query, strategy:"hybrid|tree|graph|auto", k:8, filters:{path_prefix}}` → `{items:[{text, source, path, section, score, strategy}], trace_id}`.
**Grants decide what comes back:** each result carries its source volume or table, and the caller must have READ_VOLUME (or SELECT) on it now; others are dropped before the answer. `tree` also has `GET /knowledge/{id}/outline?path=` and `GET /knowledge/{id}/section?path=&node_id=` (what an agent calls to walk a document).
Every search is traced to MLflow (an experiment `catalog.schema.name`), with the query and the sources returned, never the key.

## Seam with Agents

The Agents server's retrieval strategies are the library the indexing job uses (installed in the sandbox environment, pinned) and the Data MCP server (0016) exposes `knowledge_search`, `knowledge_outline`, `knowledge_section` as tools. Agents keeps choosing the strategy ("auto" asks it); Data never imports Agents code, the job installs its package as a customer would.

## Console (Antigravity)

Sidebar AI/ML: **Knowledge**: list (name, sources, strategies, last indexed, size), page with Sources (add volume folders or tables), Strategies, Index (button, progress from the run), **Search** (type a question, see results per strategy with sources and scores, "open file"), Outline browser, Permissions.

## Not here

Hosting the vector or graph database elsewhere (the index is tables in the customer's own storage), reranking models beyond the gateway's, per-document ACLs finer than the source's grant.

## Amendment (15 Nov 2026): embeddings happen on the server, not in the sandbox

The indexing job runs in gVisor with **no network**, so it cannot call the gateway. Indexing is two phases:
1. **Extract (sandbox job, as the person):** reads the sources (`reads` on every volume), chunks and builds the outline and graph candidates, and writes `chunks.jsonl`, `outline.jsonl` (and `graph.jsonl` when a graph strategy is set) to the run's output folder. No embeddings, no network.
2. **Embed and keep (server, after the run succeeds):** a task in the module reads those files, asks an `Embedder` for vectors in batches, and stores everything in **database tables** (not Iceberg): `kb_chunks(kb_id, chunk_id, source, path, section, text, tokens, embedding BLOB)`, `kb_outline`, `kb_graph_nodes`, `kb_graph_edges`, with `kb_state` for incremental runs. Hybrid search is keyword (a portable token-match score over `text`) plus cosine similarity computed in Rust over the vectors of the knowledge base (brute force, fine to about 100 000 chunks; pgvector is the later upgrade). Because the tables are the server's own, search needs no compute run and answers in milliseconds, and the grant filter is applied in the server per result.
- **Models come from the gateway, as the person (amended 28 Nov 2026).** There is no model of ours and no fake. `embedding` (top level, required with a hybrid strategy and only then) names a gateway endpoint of kind `embedding`; a graph strategy names `extractor`, an endpoint of kind `chat`. Create checks that each exists and that the creator may use it. The server calls them in process through `ai/gateway/call.rs`, with the same checks as the door (access, budgets, MLflow traces and usage): indexing as the person who asked (their rights as of the run, not as of the request), search as the caller, who therefore needs use of the embedding endpoint (404 without it, and nothing is asked of the gateway when they may read no source). Embedding calls carry at most 64 texts and about 30 000 tokens; a provider's 429 is waited out with backoff (5 tries); any other refusal is the run's error, shown in `last_run.error`.
- **Vectors are kept with what made them.** `kb_defs.vector_size` and `embedding_model` are set by the first index; the size comes from the endpoint's answer. An answer of another size or model than the index has is refused ("index it again with rebuild"); `POST …/index {"rebuild": true}` takes every document again and replaces the vectors.
- **Graph.** The sandbox job no longer guesses entities. After the run succeeds the server asks the `extractor` endpoint once per changed chunk for entities and relations as JSON (asked once more if the answer is not JSON; the second failure fails the run), and keeps them as graph nodes and edges. One call per chunk: at most 5000 chunks per run.
- Hybrid, tree and graph retrieval are otherwise as above; "outputs as Iceberg tables" and the DuckDB `fts`/`vss` extensions are dropped for the beta.
- Nothing here needs `server/runner/` changes.
