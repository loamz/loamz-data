import type { FeatureDefinition, ServingDefinition, ServingEndpoint } from "@/api";

// Opt-in preview data, kept in memory for this browser session only.
export const mock = () => new URLSearchParams(location.search).get("mock") === "1";
export const endpoints: ServingEndpoint[] = [{ id: "preview-endpoint", name: "sales.main.forecast", model: "sales.main.demand", version: "champion", compute: "machine", state: "stopped", replicas: 0, last_request_ms: null, requests_24h: 0, errors_24h: 0, p50_ms: null, p95_ms: null, error: null, signature: { inputs: [{ name: "units", type: "long" }, { name: "region", type: "string" }] } }];
export type MockFeature = { id: string; name: string; parent_id: string; definition: FeatureDefinition };
export const featureViews: MockFeature[] = [{ id: "preview-features", name: "sales.main.customer_features", parent_id: "preview-schema", definition: { source: "sales.main.customers", timestamp: "updated_at", entities: [{ name: "customer", key: "customer_id", type: "integer" }], features: [{ name: "orders", type: "integer", description: "" }], ttl_hours: 24, online: true } }];
export function addEndpoint(name: string, definition: ServingDefinition) { endpoints.push({ ...endpoints[0], id: crypto.randomUUID(), name, model: definition.model, version: definition.version ?? definition.alias ?? "", compute: definition.compute }); }
export function addFeature(name: string, definition: FeatureDefinition) { featureViews.push({ id: crypto.randomUUID(), name, parent_id: "preview-schema", definition }); }
