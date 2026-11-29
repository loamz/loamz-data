import { describe, expect, it } from "vitest";
import { hrefOf, parseRoute } from "./route";

describe("workflow addresses", () => {
  const ws = "0123456789ab";
  const cases = [
    ["/workflows", { screen: "workflows", ws, id: null, tab: "steps", run: null }],
    ["/workflows/approvals", { screen: "workflows", ws, id: null, tab: "approvals", run: null }],
    ["/workflows/w1", { screen: "workflows", ws, id: "w1", tab: "steps", run: null }],
    ["/workflows/w1/runs", { screen: "workflows", ws, id: "w1", tab: "runs", run: null }],
    ["/workflows/w1/runs/r9", { screen: "workflows", ws, id: "w1", tab: "runs", run: "r9" }],
    ["/workflows/w1/triggers", { screen: "workflows", ws, id: "w1", tab: "triggers", run: null }],
    ["/workflows/w1/versions", { screen: "workflows", ws, id: "w1", tab: "versions", run: null }],
  ] as const;
  it.each(cases)("%s round-trips, so Back and a shared link land on the same page", (path, route) => {
    expect(parseRoute(path, "workspace", ws)).toEqual(route);
    expect(hrefOf(route)).toBe(path);
  });
});
