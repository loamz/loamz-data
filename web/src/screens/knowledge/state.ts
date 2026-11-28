import type { Knowledge, KnowledgeRefresh, KnowledgeState } from "@/api";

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

export const refreshText: Record<KnowledgeRefresh, string> = { manual: "When you ask", on_change: "When its files change" };

/** The files the newest index left out, as a person reads them: how many, the first few with why, and how many more there are. */
export function leftOut(k: Knowledge): { count: number; files: { path: string; reason: string }[]; more: number } {
  const files = k.last_run?.left_out ?? [];
  const count = k.last_run?.left_out_count ?? 0;
  return { count, files, more: Math.max(0, count - files.length) };
}

/** What the person is told about how the knowledge base keeps itself up to date; nothing for one that is refreshed by hand. */
export function refreshLine(k: Knowledge): string {
  if (k.refresh.mode === "manual") return "";
  const looked = k.refresh.checked_ms ? `last checked ${new Date(k.refresh.checked_ms).toLocaleString()}` : "not checked yet";
  return `Refreshes when its files change (${looked}).`;
}
