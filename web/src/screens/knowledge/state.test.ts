import { expect, it } from "vitest";
import type { Knowledge } from "@/api";
import { indexLabel, isBusy, leftOut, mayChange, needsRebuild, refreshLine } from "./state";

const base: Knowledge = { id: "k", name: "policies", description: "", strategies: ["tree"], state: "not_indexed", documents: 0, chunks: 0, indexed_ms: null, last_run: null, refresh: { mode: "manual" } };

it("offers the Index button only to those sent the definition, and not while indexing", () => {
  expect(mayChange(base)).toBe(false);
  expect(mayChange({ ...base, definition: { description: "", sources: [], strategies: [], refresh: { mode: "manual" } } })).toBe(true);
  expect(isBusy({ ...base, state: "indexing" })).toBe(true);
  expect(isBusy({ ...base, state: "ready" })).toBe(false);
});

it("says re-index once something was indexed, and asks for a rebuild when the server does", () => {
  expect(indexLabel(base)).toBe("Index now");
  expect(indexLabel({ ...base, indexed_ms: 5 })).toBe("Re-index");
  expect(needsRebuild({ ...base, last_run: { run_id: "r", state: "failed", error: "index it again with rebuild", at_ms: 1, automatic: false, left_out_count: 0, left_out: [] } })).toBe(true);
  expect(needsRebuild(base)).toBe(false);
});

it("names the files an index left out, and how many more there are, so a half-missing folder is never shown as complete", () => {
  expect(leftOut(base)).toEqual({ count: 0, files: [], more: 0 });
  const run = { run_id: "r", state: "succeeded", error: "", at_ms: 1, automatic: false, left_out_count: 60, left_out: [{ path: "a.pdf", reason: "protected by a password" }] };
  expect(leftOut({ ...base, last_run: run })).toEqual({ count: 60, files: run.left_out, more: 59 });
});

it("says how a knowledge base keeps up to date only when it does so by itself", () => {
  expect(refreshLine(base)).toBe("");
  expect(refreshLine({ ...base, refresh: { mode: "on_change" } })).toBe("Refreshes when its files change (not checked yet).");
  expect(refreshLine({ ...base, refresh: { mode: "on_change", checked_ms: 1 } })).toMatch(/^Refreshes when its files change \(last checked .+\)\.$/);
});
