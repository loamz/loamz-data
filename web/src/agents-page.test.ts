import { describe, expect, it } from "vitest";
import { hrefOf, parseRoute } from "./route";

describe("Agents console", () => {
  it("round trips list and detail routes", () => {
    expect(parseRoute("/ai/agents", "workspace", "workspace")).toEqual({ screen: "agents", ws: "workspace", id: null });
    const route = { screen: "agents", ws: "workspace", id: "an id" } as const;
    expect(parseRoute(hrefOf(route), "workspace", "workspace")).toEqual(route);
  });
});
