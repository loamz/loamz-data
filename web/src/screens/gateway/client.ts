import { ApiError, send } from "@/api";
import { mockRequest, mockStream } from "@/mocks/gateway";

export type Model = { id: string; provider: string; model: string; kind: string; budget_left_usd: number | null };
export type Endpoint = { id: string; name: string; description: string; kind: string; models: { provider: string; model: string; secret: string; weight: number; fallback_order: number }[]; used_by: number; created_ms: number };
export type Secret = { name: string; provider: string; api_base: string | null; created_ms: number; last_used_ms: number | null };
export type Budget = { id: string; scope: string; target: string | null; amount_usd: number; period: string; action: string; spent_usd: number; resets_ms: number };
export type UsageRow = { key: string; label: string; requests: number; input_tokens: number; output_tokens: number; cost_usd: number };
export type Trace = { id: string; endpoint: string; person: string; at_ms: number; input_tokens: number; output_tokens: number; cost_usd: number; latency_ms: number; status: string; mlflow_trace_id: string };
export type Tool = { name: string; description: string; input_schema: Record<string, unknown> };
export type Message = { role: "system" | "user" | "assistant" | "tool"; content: string; tool_call_id?: string; tool_calls?: unknown[] };
const root = (ws: string) => `/api/v1/workspaces/${encodeURIComponent(ws)}`;
export const mock = () => new URLSearchParams(location.search).get("mock") === "1";
/** Optional failure scenarios for browser previews; never used for live requests. */
export function mockFailure(search: string, isChat = false): ApiError | null {
  const mode = new URLSearchParams(search).get("mockError");
  if (mode === "forbidden") return new ApiError(404, "Not found.");
  if (mode === "error") return new ApiError(500, "The gateway is unavailable.");
  if (mode === "budget" && isChat) return new ApiError(429, "Budget exceeded.");
  return null;
}
export async function request<T>(ws: string, path: string, method = "GET", body?: object): Promise<T> {
  if (mock()) { const failure = mockFailure(location.search); if (failure) throw failure; return mockRequest(ws, path, method, body) as Promise<T>; }
  const response = await send(method, `${root(ws)}${path}`, body);
  if (response.status === 204 || response.headers.get("content-length") === "0") return undefined as T;
  const text = await response.text();
  return text ? JSON.parse(text) as T : undefined as T;
}
export const models = (ws: string) => request<{ data: Model[] }>(ws, "/gateway/v1/models");
export const functions = (ws: string) => request<{ items: Tool[] }>(ws, "/functions");
export async function chat(ws: string, body: object, onChunk: (chunk: Record<string, any>) => void) {
  if (mock()) { const failure = mockFailure(location.search, true); if (failure) throw failure; return mockStream(ws, body, onChunk); }
  const response = await send("POST", `${root(ws)}/gateway/v1/chat/completions`, body);
  if (!response.body) throw new Error("The response did not contain a stream.");
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let buffer = "";
  for (;;) {
    const { value, done } = await reader.read();
    buffer += decoder.decode(value, { stream: !done });
    const events = buffer.split(/\r?\n\r?\n/);
    buffer = events.pop() ?? "";
    if (done && buffer.trim()) { events.push(buffer); buffer = ""; }
    for (const event of events) {
      const data = event.split(/\r?\n/).filter((line) => line.startsWith("data:")).map((line) => line.slice(5).trimStart()).join("\n");
      if (data && data !== "[DONE]") onChunk(JSON.parse(data));
    }
    if (done) break;
  }
}
