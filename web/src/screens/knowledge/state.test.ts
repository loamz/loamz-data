import { expect, it } from "vitest";
import type { Knowledge } from "@/api";
import { indexLabel, isBusy, mayChange, needsRebuild } from "./state";

const base: Knowledge = { id: "k", name: "policies", description: "", strategies: ["tree"], state: "not_indexed", documents: 0, chunks: 0, indexed_ms: null, last_run: null };

it("offers the Index button only to those sent the definition, and not while indexing", () => {
  expect(mayChange(base)).toBe(false);
  expect(mayChange({ ...base, definition: { description: "", sources: [], strategies: [], refresh: { mode: "manual" } } })).toBe(true);
  expect(isBusy({ ...base, state: "indexing" })).toBe(true);
  expect(isBusy({ ...base, state: "ready" })).toBe(false);
});

it("says re-index once something was indexed, and asks for a rebuild when the server does", () => {
  expect(indexLabel(base)).toBe("Index now");
  expect(indexLabel({ ...base, indexed_ms: 5 })).toBe("Re-index");
  expect(needsRebuild({ ...base, last_run: { run_id: "r", state: "failed", error: "index it again with rebuild", at_ms: 1 } })).toBe(true);
  expect(needsRebuild(base)).toBe(false);
});
