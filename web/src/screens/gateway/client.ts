import { send } from "@/api";

export type Endpoint = { id: string; name: string; description: string; kind: string; models: { provider: string; model: string; secret: string; weight: number; fallback_order: number }[]; used_by: number; created_ms: number };
export type Secret = { name: string; provider: string; api_base: string | null; created_ms: number; last_used_ms: number | null };
export type Budget = { id: string; scope: string; target: string | null; amount_usd: number; period: string; action: string; spent_usd: number; resets_ms: number };
export type UsageRow = { key: string; label: string; requests: number; input_tokens: number; output_tokens: number; cost_usd: number };
export type Trace = { id: string; endpoint: string; person: string; at_ms: number; input_tokens: number; output_tokens: number; cost_usd: number; latency_ms: number; status: string; mlflow_trace_id: string };
const root = (ws: string) => `/api/v1/workspaces/${encodeURIComponent(ws)}`;
export async function request<T>(ws: string, path: string, method = "GET", body?: object): Promise<T> {
  const response = await send(method, `${root(ws)}${path}`, body);
  if (response.status === 204 || response.headers.get("content-length") === "0") return undefined as T;
  const text = await response.text();
  return text ? JSON.parse(text) as T : undefined as T;
}
