import { describe, expect, it } from "vitest";
import { buildDefinition, emptyDraft, previewKeys, typeOf } from "./definition";

const columns = [
  { name: "user_id", type: "long" },
  { name: "event_ts", type: "timestamptz" },
  { name: "clicks", type: "long" },
  { name: "score", type: "double" },
];
const draft = { ...emptyDraft, source: "ml.fs.events", timestamp: "event_ts", entities: [{ name: "", key: "user_id" }], features: [{ name: "clicks", description: " clicks " }, { name: "score", description: "" }] };

describe("the feature view definition", () => {
  it("takes its types from the source's columns", () => {
    expect(buildDefinition({ ...draft, ttlHours: "24", online: true, connection: "features_pg" }, columns)).toEqual({
      ok: true,
      definition: {
        entities: [{ name: "user_id", key: "user_id", type: "int64" }],
        source: "ml.fs.events",
        timestamp: "event_ts",
        features: [{ name: "clicks", type: "int64", description: "clicks" }, { name: "score", type: "float64", description: "" }],
        ttl_hours: 24,
        online: true,
        connection: "features_pg",
      },
    });
    expect(typeOf("decimal(10,2)")).toBeNull();
  });
  it("names no connection when it is not online, and refuses what cannot be sent", () => {
    const built = buildDefinition({ ...draft, connection: "features_pg" }, columns);
    expect(built.ok && built.definition.connection).toBeNull();
    expect(buildDefinition({ ...draft, online: true }, columns).ok).toBe(false);
    expect(buildDefinition({ ...draft, ttlHours: "1.5" }, columns).ok).toBe(false);
    expect(buildDefinition({ ...draft, features: [{ name: "event_ts", description: "" }] }, columns).ok).toBe(false);
  });
  it("sends preview keys as the types the view has", () => {
    const built = buildDefinition(draft, columns);
    if (!built.ok) throw new Error(built.error);
    expect(previewKeys(built.definition, { user_id: " 12 " })).toEqual({ ok: true, row: { user_id: 12 } });
    expect(previewKeys(built.definition, { user_id: "x" }).ok).toBe(false);
    expect(previewKeys(built.definition, {}).ok).toBe(false);
  });
});
