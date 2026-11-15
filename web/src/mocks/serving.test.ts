import { expect, it } from "vitest";
import { addEndpoint, addFeature, endpoints, featureViews } from "./serving";

it("adds usable preview endpoint and feature definitions", () => {
  addEndpoint("demo", { model: "sales.main.model", alias: "champion", compute: null, memory_mb: 1024, cpu_millis: 1000, idle_minutes: 15, min_instances: 0, env: {} });
  expect(endpoints.at(-1)?.model).toBe("sales.main.model");
  const definition = { source: "sales.main.table", timestamp: "at", entities: [{ name: "customer", key: "customer_id", type: "integer" }], features: [{ name: "total", type: "number", description: "" }], ttl_hours: null, online: true };
  addFeature("demo", definition);
  expect(featureViews.at(-1)?.definition).toEqual(definition);
});

it("keeps preview grants and materialization history separate per object", async () => {
  const mock = await import("./serving");
  mock.setPreviewGrant("one", "Alice", "Contributor");
  expect(mock.previewGrants("one")).toContainEqual({ principal: "Alice", role: "Contributor" });
  expect(mock.previewGrants("two")).not.toContainEqual({ principal: "Alice", role: "Contributor" });
  mock.removePreviewGrant("one", "Alice");
  expect(mock.previewGrants("one")).not.toContainEqual({ principal: "Alice", role: "Contributor" });
  mock.previewMaterialize("one");
  expect(mock.previewHistory("one")[0].state).toBe("Queued");
  expect(mock.previewHistory("two")).toEqual([]);
});

it("records a preview invocation and starts the stopped endpoint", async () => {
  const mock = await import("./serving");
  const endpoint = mock.endpoints[0];
  const count = endpoint.requests_24h;
  expect(mock.previewInvoke(endpoint.id)).toEqual({ predictions: [42] });
  expect(endpoint.state).toBe("ready");
  expect(endpoint.requests_24h).toBe(count + 1);
  expect(mock.previewCalls(endpoint.id)[0].person).toBe("You");
});
