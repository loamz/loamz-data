import { describe, expect, it } from "vitest";
import { isPlace, readMessage } from "./agentsConsole";

const ORIGIN = "https://agents.example.test";
const frame = {} as Window;
const said = (data: unknown, from: { origin?: string; source?: Window | null } = {}) =>
  readMessage({ origin: ORIGIN, source: frame, data, ...from }, ORIGIN, frame);

describe("what the framed console says", () => {
  it("is heard only from the frame, at the console's own address", () => {
    const ready = { loamz: "agents-ready" };
    expect(said(ready)).toEqual(ready);
    expect(said(ready, { origin: `${ORIGIN}.other.test` })).toBeNull();
    expect(said(ready, { source: {} as Window })).toBeNull();
    expect(readMessage({ origin: ORIGIN, source: null, data: ready }, ORIGIN, null)).toBeNull();
  });

  it("is one of three things", () => {
    expect(said({ loamz: "agents-sign-out" })).toEqual({ loamz: "agents-sign-out" });
    expect(said({ loamz: "agents-place", place: "/agents?id=a1" })).toEqual({ loamz: "agents-place", place: "/agents?id=a1" });
    for (const other of [null, "agents-ready", {}, { loamz: "agents-token" }, { loamz: "agents-place" }, { loamz: "agents-place", place: "//evil.example" }]) {
      expect(said(other)).toBeNull();
    }
  });

  it("names a place within the console and never another site", () => {
    expect(["/", "/chat?thread=t1", "/workflows/run?id=r1"].every(isPlace)).toBe(true);
    expect(["", "agents", "//evil.example", "/\\evil.example", "https://evil.example", 7].some(isPlace)).toBe(false);
  });
});
