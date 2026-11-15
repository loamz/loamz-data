import { describe, expect, it } from "vitest";
import { mockFailure } from "./client";
import { mockRequest, mockStream } from "@/mocks/gateway";

describe("gateway mock", () => {
  it("offers opt-in forbidden, error and budget failure states", () => {
    expect(mockFailure("?mock=1&mockError=forbidden")?.status).toBe(404);
    expect(mockFailure("?mock=1&mockError=error")?.status).toBe(500);
    expect(mockFailure("?mock=1&mockError=budget")).toBeNull();
    expect(mockFailure("?mock=1&mockError=budget", true)?.status).toBe(429);
    expect(mockFailure("?mock=1", true)).toBeNull();
  });
  it("isolates workspaces and never returns a provider key", async () => {
    await mockRequest("first", "/gateway/secrets", "POST", { name: "test", provider: "openai", api_key: "private-value" });
    const first = await mockRequest("first", "/gateway/secrets", "GET");
    const second = await mockRequest("second", "/gateway/secrets", "GET");
    expect(JSON.stringify(first)).not.toContain("private-value");
    expect(second).toEqual({ items: [] });
  });
  it("covers endpoint, access, budget, usage and delete operations", async () => {
    const ws = "lifecycle";
    const endpoint = await mockRequest(ws, "/gateway/endpoints", "POST", { name: "chat", kind: "chat", models: [{ provider: "openai", model: "model", secret: "key", weight: 1 }] }) as { id: string };
    expect(await mockRequest(ws, "/gateway/v1/models", "GET")).toMatchObject({ data: [{ id: "chat" }] });
    await mockRequest(ws, `/gateway/endpoints/${endpoint.id}/access`, "PUT", { principals: [{ principal: "group:team", can: "use" }] });
    expect(await mockRequest(ws, `/gateway/endpoints/${endpoint.id}/access`, "GET")).toEqual({ principals: [{ principal: "group:team", can: "use" }] });
    const budget = await mockRequest(ws, "/gateway/budgets", "PUT", { scope: "workspace", amount_usd: 1, period: "day", action: "reject" }) as { id: string };
    await mockStream(ws, { model: "chat" }, () => {});
    expect(await mockRequest(ws, "/gateway/usage?by=endpoint", "GET")).toMatchObject({ items: [{ label: "chat", requests: 1 }] });
    expect(await mockRequest(ws, "/gateway/traces", "GET")).toMatchObject({ items: [{ endpoint: "chat" }] });
    await mockRequest(ws, `/gateway/budgets/${budget.id}`, "DELETE");
    await mockRequest(ws, `/gateway/endpoints/${endpoint.id}`, "DELETE");
    expect(await mockRequest(ws, "/gateway/budgets", "GET")).toEqual({ items: [] });
    expect(await mockRequest(ws, "/gateway/endpoints", "GET")).toEqual({ items: [] });
  });
  it("offers and runs a mock function", async () => {
    const chunks: Record<string, any>[] = [];
    await mockStream("tool", { tools: [{}], messages: [{ role: "user" }] }, (chunk) => chunks.push(chunk));
    expect(chunks[0].choices[0].delta.tool_calls[0].function.name).toBe("tool_0");
    expect(await mockRequest("tool", "/functions/demo.examples.greet/call", "POST", { arguments: { name: "Ada" } })).toMatchObject({ result: "Hello, Ada!" });
  });
  it("emits text and token usage in stream chunks", async () => {
    const chunks: Record<string, any>[] = [];
    await mockStream("test", {}, (chunk) => chunks.push(chunk));
    expect(chunks[0].choices[0].delta.content).toBeTruthy();
    expect(chunks[1].usage.completion_tokens).toBeGreaterThan(0);
  });
});
