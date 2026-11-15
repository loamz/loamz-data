import { describe, expect, it } from "vitest";
import { ApiError } from "@/api";
import { mockKnowledge } from "./knowledge";

describe("knowledge mock", () => {
  it("copies definitions, persists sources, and indexes the created base", async () => {
    const definition = { description: "Handbook", sources: [{ kind: "volume" as const, path: "c.s.v/docs", globs: ["**/*.md"] }], strategies: [{ kind: "tree" as const }], refresh: { mode: "manual" as const } };
    const made = await mockKnowledge.create("handbook", "schema", definition);
    definition.sources[0].path = "changed";
    expect((await mockKnowledge.get(made.id)).definition.sources[0].path).toBe("c.s.v/docs");
    await mockKnowledge.index(made.id);
    expect((await mockKnowledge.get(made.id)).state).toBe("Ready");
  });
  it("reports hidden or missing knowledge and returns matching search strategy", async () => {
    await expect(mockKnowledge.get("unknown")).rejects.toBeInstanceOf(ApiError);
    expect((await mockKnowledge.search("question", "graph"))[0].strategy).toBe("graph");
    expect(await mockKnowledge.search(" ", "auto")).toEqual([]);
  });
});
