import { describe, expect, it } from "vitest";
import { mockRequest, mockStream } from "@/mocks/gateway";

describe("gateway mock", () => {
  it("isolates workspaces and never returns a provider key", async () => {
    await mockRequest("first", "/gateway/secrets", "POST", { name: "test", provider: "openai", api_key: "private-value" });
    const first = await mockRequest("first", "/gateway/secrets", "GET");
    const second = await mockRequest("second", "/gateway/secrets", "GET");
    expect(JSON.stringify(first)).not.toContain("private-value");
    expect(second).toEqual({ items: [] });
  });
  it("emits text and token usage in stream chunks", async () => {
    const chunks: Record<string, any>[] = [];
    await mockStream("test", {}, (chunk) => chunks.push(chunk));
    expect(chunks[0].choices[0].delta.content).toBeTruthy();
    expect(chunks[1].usage.completion_tokens).toBeGreaterThan(0);
  });
});
