import { describe, expect, it } from "vitest";
import { hrefOf, parseRoute } from "./route";
import { agents, tools } from "./mocks/agents";

describe("Agents console", () => {
  it("round trips list and detail routes", () => {
    expect(parseRoute("/ai/agents", "workspace", "workspace")).toEqual({ screen: "agents", ws: "workspace", id: null });
    const route = { screen: "agents", ws: "workspace", id: "an id" } as const;
    expect(parseRoute(hrefOf(route), "workspace", "workspace")).toEqual(route);
  });
  it("supplies executable mock tool schemas", () => {
    expect(agents[0].allowed_tools).toContain(tools[0].name);
    expect(tools[0].input_schema).toMatchObject({ type: "object" });
  });
});
