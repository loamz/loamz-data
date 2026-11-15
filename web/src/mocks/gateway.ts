import type { Budget, Endpoint, Secret, Tool, Trace, UsageRow } from "@/screens/gateway/client";

type State = { endpoints: Endpoint[]; secrets: Secret[]; budgets: Budget[]; traces: Trace[]; access: Record<string, string[]> };
const states = new Map<string, State>();
function state(ws: string): State {
  let s = states.get(ws);
  if (!s) { s = { endpoints: [], secrets: [], budgets: [], traces: [], access: {} }; states.set(ws, s); }
  return s;
}
const tools: Tool[] = [{ name: "demo.examples.greet", description: "Example greeting", input_schema: { type: "object", properties: { name: { type: "string" } }, required: ["name"] } }];
export async function mockRequest(ws: string, path: string, method: string, body?: object): Promise<unknown> {
  const s = state(ws); const b = (body ?? {}) as Record<string, any>;
  const [url] = path.split("?"); const parts = url.split("/").filter(Boolean);
  if (url === "/functions") return { items: tools };
  if (parts[0] === "functions" && parts[2] === "call" && method === "POST" && decodeURIComponent(parts[1] ?? "") === tools[0]?.name) return { state: "succeeded", result: `Hello, ${String(b.arguments?.name ?? "there")}!` };
  if (url === "/gateway/v1/models") return { data: s.endpoints.map((e) => ({ id: e.name, provider: e.models[0]?.provider, model: e.models[0]?.model, kind: e.kind, budget_left_usd: null })) };
  if (url === "/gateway/endpoints") {
    if (method === "POST") { const item = { ...b, id: crypto.randomUUID(), used_by: 0, created_ms: Date.now() } as Endpoint; s.endpoints.push(item); return item; }
    return { items: s.endpoints };
  }
  if (parts[1] === "endpoints" && parts[2]) {
    const id = decodeURIComponent(parts[2]);
    if (parts[3] === "access") { if (method === "PUT") s.access[id] = (b.principals ?? []).map((x: { principal: string }) => x.principal); return { principals: (s.access[id] ?? []).map((principal) => ({ principal, can: "use" })) }; }
    if (method === "DELETE") s.endpoints = s.endpoints.filter((e) => e.id !== id);
    return;
  }
  if (url === "/gateway/secrets") {
    if (method === "POST") { const item = { name: b.name, provider: b.provider, api_base: b.api_base || null, created_ms: Date.now(), last_used_ms: null }; s.secrets.push(item); return item; }
    return { items: s.secrets };
  }
  if (parts[1] === "secrets" && parts[2]) { if (method === "DELETE") s.secrets = s.secrets.filter((x) => x.name !== decodeURIComponent(parts[2])); return; }
  if (url === "/gateway/budgets") { if (method === "PUT") { const item = { ...b, id: crypto.randomUUID(), spent_usd: 0, resets_ms: Date.now() + 86400000 } as Budget; s.budgets.push(item); return item; } return { items: s.budgets }; }
  if (parts[1] === "budgets" && parts[2] && method === "DELETE") { s.budgets = s.budgets.filter((x) => x.id !== decodeURIComponent(parts[2])); return; }
  if (url === "/gateway/traces") return { items: s.traces };
  if (url === "/gateway/usage") { const group = new URLSearchParams(path.split("?")[1]).get("by"); const rows = new Map<string, UsageRow>(); for (const t of s.traces) { const label = group === "endpoint" ? t.endpoint : group === "person" ? t.person : new Date(t.at_ms).toISOString().slice(0, 10); const row = rows.get(label) ?? { key: label, label, requests: 0, input_tokens: 0, output_tokens: 0, cost_usd: 0 }; row.requests++; row.input_tokens += t.input_tokens; row.output_tokens += t.output_tokens; row.cost_usd += t.cost_usd; rows.set(label, row); } const items = [...rows.values()]; const total = items.reduce((a, b) => ({ ...a, requests: a.requests + b.requests, input_tokens: a.input_tokens + b.input_tokens, output_tokens: a.output_tokens + b.output_tokens, cost_usd: a.cost_usd + b.cost_usd }), { key: "total", label: "Total", requests: 0, input_tokens: 0, output_tokens: 0, cost_usd: 0 }); return { items, total }; }
  throw new Error("Mock route is not available.");
}
export async function mockStream(ws: string, body: object, onChunk: (chunk: Record<string, any>) => void) { const payload = body as { model?: string; tools?: unknown[]; messages?: { role: string }[] }; const model = String(payload.model ?? ""); if (payload.tools?.length && payload.messages?.at(-1)?.role === "user") { onChunk({ choices: [{ delta: { tool_calls: [{ index: 0, id: "mock-call", function: { name: "tool_0", arguments: '{"name":"there"}' } }] } }] }); return; } const id = crypto.randomUUID(); state(ws).traces.push({ id, endpoint: model, person: "You", at_ms: Date.now(), input_tokens: 12, output_tokens: 6, cost_usd: 0, latency_ms: 1, status: "ok", mlflow_trace_id: id }); onChunk({ choices: [{ delta: { content: "This is a mock response." } }] }); onChunk({ choices: [], usage: { prompt_tokens: 12, completion_tokens: 6 } }); }
