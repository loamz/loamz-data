import type { FeatureDefinition, ServingDefinition, ServingEndpoint } from "@/api";

// Opt-in preview data, kept in memory for this browser session only.
export const mock = () => new URLSearchParams(location.search).get("mock") === "1";
export const endpoints: ServingEndpoint[] = [{ id: "preview-endpoint", name: "sales.main.forecast", model: "sales.main.demand", version: "champion", compute: "machine", state: "stopped", replicas: 0, last_request_ms: null, requests_24h: 0, errors_24h: 0, p50_ms: null, p95_ms: null, error: null, signature: { inputs: [{ name: "units", type: "long" }, { name: "region", type: "string" }] } }];
export type MockFeature = { id: string; name: string; parent_id: string; definition: FeatureDefinition };
export const featureViews: MockFeature[] = [{ id: "preview-features", name: "sales.main.customer_features", parent_id: "preview-schema", definition: { source: "sales.main.customers", timestamp: "updated_at", entities: [{ name: "customer", key: "customer_id", type: "integer" }], features: [{ name: "orders", type: "integer", description: "" }], ttl_hours: 24, online: true } }];
export function addEndpoint(name: string, definition: ServingDefinition) { endpoints.push({ id: crypto.randomUUID(), name, model: definition.model, version: definition.version ?? definition.alias ?? "", compute: definition.compute, state: "stopped", replicas: 0, last_request_ms: null, requests_24h: 0, errors_24h: 0, p50_ms: null, p95_ms: null, error: null }); }
export function addFeature(name: string, definition: FeatureDefinition) { featureViews.push({ id: crypto.randomUUID(), name, parent_id: "preview-schema", definition }); }

export interface PreviewGrant { principal: string; role: "Reader" | "Contributor" | "Owner" }
export interface PreviewMaterialization { at: number; state: "Completed" | "Queued"; files: number }
export interface PreviewCall { person: string; at: number; latency: number }
const grants = new Map<string, PreviewGrant[]>();
const history = new Map<string, PreviewMaterialization[]>();
const calls = new Map<string, PreviewCall[]>();

export function previewGrants(id: string): PreviewGrant[] {
  return grants.get(id) ?? [{ principal: "Ana", role: "Owner" }, { principal: "Data science", role: "Reader" }];
}
export function setPreviewGrant(id: string, principal: string, role: PreviewGrant["role"]): void {
  const name = principal.trim();
  if (!name) return;
  grants.set(id, [...previewGrants(id).filter((grant) => grant.principal.toLowerCase() !== name.toLowerCase()), { principal: name, role }]);
}
export function removePreviewGrant(id: string, principal: string): void {
  grants.set(id, previewGrants(id).filter((grant) => grant.principal !== principal));
}
export function previewHistory(id: string): PreviewMaterialization[] {
  return history.get(id) ?? (id === "preview-features" ? [{ at: Date.now() - 86400000, state: "Completed", files: 128 }] : []);
}
export function previewMaterialize(id: string): void {
  history.set(id, [{ at: Date.now(), state: "Queued", files: 0 }, ...previewHistory(id)]);
}
export function previewCalls(id: string): PreviewCall[] {
  return calls.get(id) ?? (id === "preview-endpoint" ? [{ person: "Ana", at: Date.now() - 3600000, latency: 28 }, { person: "Data science", at: Date.now() - 7200000, latency: 35 }] : []);
}
export function previewInvoke(id: string): object {
  const endpoint = endpoints.find((e) => e.id === id);
  if (!endpoint) throw new Error("Endpoint is unavailable");
  endpoint.state = "ready";
  endpoint.replicas = 1;
  endpoint.last_request_ms = Date.now();
  endpoint.requests_24h += 1;
  calls.set(id, [{ person: "You", at: Date.now(), latency: 25 }, ...previewCalls(id)]);
  return { predictions: [42] };
}
