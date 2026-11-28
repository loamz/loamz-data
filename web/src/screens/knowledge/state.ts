import type { Knowledge, KnowledgeState } from "@/api";

export const stateText: Record<KnowledgeState, string> = { not_indexed: "Not indexed", indexing: "Indexing", ready: "Ready", failed: "Failed" };

/** Only someone who may change a knowledge base is sent its definition, so only they get the Index button and the sources. */
export const mayChange = (k: Knowledge): boolean => k.definition !== undefined;

/** The server asks for a rebuild when the embedding endpoint's model changed since the index was made. */
export const needsRebuild = (k: Knowledge): boolean => /rebuild/i.test(k.last_run?.error ?? "");

export const indexLabel = (k: Knowledge): string => (k.indexed_ms ? "Re-index" : "Index now");

/** Indexing runs in the background; the page looks again every few seconds until it is over. */
export const POLL_MS = 5000;
export const isBusy = (k: Knowledge): boolean => k.state === "indexing";

export function lastIndexed(k: Knowledge): string {
  return k.indexed_ms ? new Date(k.indexed_ms).toLocaleString() : "—";
}
