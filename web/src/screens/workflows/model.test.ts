import { describe, expect, it } from "vitest";
import type { Definition, Step } from "@/workflows";
import { layout, newStep, problems, removeStep, renameStep, say, summary, waitText, wouldLoop } from "./model";

const step = (id: string, needs: string[] = [], extra: Partial<Step> = {}): Step => ({ id, kind: "wait", needs, seconds: 60, ...extra });

describe("layout", () => {
  it("puts a step one column right of the deepest step it needs", () => {
    const { columns } = layout([step("a"), step("b", ["a"]), step("c", ["a"]), step("d", ["b", "c"])]);
    expect(columns).toEqual([["a"], ["b", "c"], ["d"]]);
  });
  it("does not hang on a cycle", () => {
    expect(layout([step("a", ["b"]), step("b", ["a"])]).columns.flat().sort()).toEqual(["a", "b"]);
  });
});

describe("editing", () => {
  const d: Definition = { name: "w", params: {}, steps: [step("a"), step("b", ["a"]), step("c", ["b"], { kind: "set", value: { ref: "steps.b.result" } })] };
  it("takes a step out and joins what followed it to what it followed", () => {
    expect(removeStep(d, "b").steps.map((s) => [s.id, s.needs])).toEqual([["a", []], ["c", ["a"]]]);
  });
  it("renames a step everywhere, references included", () => {
    const r = renameStep(d, "b", "ask");
    expect(r.steps.map((s) => s.id)).toEqual(["a", "ask", "c"]);
    expect(r.steps[2]?.needs).toEqual(["ask"]);
    expect(r.steps[2]?.value).toEqual({ ref: "steps.ask.result" });
  });
  it("sees a loop before it is drawn", () => {
    expect(wouldLoop(d.steps, "a", "c")).toBe(false);
    expect(wouldLoop(d.steps, "c", "a")).toBe(true);
    expect(wouldLoop(d.steps, "a", "a")).toBe(true);
  });
  it("gives a new step a free name", () => {
    expect(newStep(d.steps, "wait", "c").id).toBe("wait");
    expect(newStep([step("wait")], "wait", null).id).toBe("wait-2");
  });
});

describe("words", () => {
  it("says a condition in one line", () => {
    expect(say({ op: "eq", args: [{ ref: "steps.check.result.ok" }, true] })).toBe("steps.check.result.ok = true");
  });
  it("says a wait in the largest whole unit", () => {
    expect([waitText(45), waitText(600), waitText(7200), waitText(172800)]).toEqual(["45 s", "10 min", "2 h", "2 d"]);
  });
  it("summarizes an agent step with its name", () => {
    expect(summary({ id: "x", kind: "agent", needs: [], agent: "a1", prompt: "Hello" }, { a1: "Analyst" })).toBe("Analyst: Hello");
  });
});

describe("a pipeline step", () => {
  it("starts with an hour to finish and asks for a pipeline", () => {
    const made = newStep([], "pipeline", null);
    expect(made.timeout_s).toBe(3600);
    expect(problems({ name: "w", params: {}, steps: [made] })).toEqual(["Step pipeline: choose a pipeline."]);
    expect(summary({ ...made, pipeline: "p1" }, { p1: "nightly" })).toBe("nightly");
  });
});

describe("problems", () => {
  it("names what the server would refuse", () => {
    expect(problems({ name: "w", params: {}, steps: [] })).toEqual(["Add a first step."]);
    expect(problems({ name: "w", params: {}, steps: [{ id: "a", kind: "agent", needs: [], agent: "" }, { id: "Bad id", kind: "wait", needs: [] }] })).toHaveLength(2);
    expect(problems({ name: "w", params: {}, steps: [step("a")] })).toEqual([]);
  });
});
