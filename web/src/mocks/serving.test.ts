import { expect, it } from "vitest";
import { addEndpoint, addFeature, endpoints, featureViews } from "./serving";

it("adds usable preview endpoint and feature definitions", () => {
  addEndpoint("demo", { model: "sales.main.model", alias: "champion", compute: null, memory_mb: 1024, cpu_millis: 1000, idle_minutes: 15, min_instances: 0, env: {} });
  expect(endpoints.at(-1)?.model).toBe("sales.main.model");
  const definition = { source: "sales.main.table", timestamp: "at", entities: [{ name: "customer", key: "customer_id", type: "integer" }], features: [{ name: "total", type: "number", description: "" }], ttl_hours: null, online: true };
  addFeature("demo", definition);
  expect(featureViews.at(-1)?.definition).toEqual(definition);
});
