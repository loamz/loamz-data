import { describe, expect, it } from "vitest";
import { buildDefinition, emptyDraft, pinLabel, toDraft } from "./definition";
import { invocationExample } from "./example";

describe("the endpoint definition", () => {
  const draft = { ...emptyDraft, model: "nyc.main.fares", version: "3", compute: "this-machine", memoryGb: "2", cpus: "0.5", secrets: ["api_key", "api_key", "db"] };

  it("is built the way the server reads it", () => {
    const built = buildDefinition(draft);
    expect(built).toEqual({
      ok: true,
      definition: { model: "nyc.main.fares", version: "3", compute: "this-machine", memory_mb: 2048, cpu_millis: 500, idle_minutes: 15, min_instances: 0, env: { LOAMZ_SECRET_API_KEY: "api_key", LOAMZ_SECRET_DB: "db" } },
    });
  });
  it("sends an alias instead of a version, never both, and any compute as null", () => {
    const built = buildDefinition({ ...draft, pin: "alias", alias: "champion", compute: "" });
    expect(built.ok && built.definition).toMatchObject({ alias: "champion", compute: null });
    expect(built.ok && "version" in built.definition).toBe(false);
  });
  it("refuses only what cannot be sent", () => {
    expect(buildDefinition({ ...draft, model: "" })).toEqual({ ok: false, error: "Choose the registered model." });
    expect(buildDefinition({ ...draft, version: " " })).toEqual({ ok: false, error: "Enter the model version." });
    expect(buildDefinition({ ...draft, memoryGb: "lots" }).ok).toBe(false);
  });
  it("fills the dialog back from a saved definition", () => {
    const built = buildDefinition({ ...draft, pin: "alias", alias: "champion", minInstances: "1" });
    if (!built.ok) throw new Error(built.error);
    const again = toDraft(built.definition);
    expect(again).toMatchObject({ pin: "alias", alias: "champion", minInstances: "1", memoryGb: "2", cpus: "0.5", compute: "this-machine" });
    expect(again.secrets.sort()).toEqual(["api_key", "db"]);
    // Set through the API; saving from the dialog keeps it.
    const kept = buildDefinition(toDraft({ ...built.definition, feature_views: ["ml.fs.stats"] }));
    expect(kept.ok && kept.definition.feature_views).toEqual(["ml.fs.stats"]);
    expect(pinLabel(built.definition)).toBe("@champion");
    expect(pinLabel({ version: "3" })).toBe("v3");
    // The server answers the unused one as null.
    expect(pinLabel({ version: "3", alias: null })).toBe("v3");
    expect(pinLabel({ version: null, alias: "champion" })).toBe("@champion");
    expect(toDraft({ ...built.definition, version: "3", alias: null }).pin).toBe("version");
  });
});

describe("the Try it example", () => {
  it("uses the model signature", () => {
    expect(JSON.parse(invocationExample({ inputs: '[{"name":"units","type":"long"},{"name":"city","type":"string"}]' }))).toEqual({ dataframe_split: { columns: ["units", "city"], data: [[0, ""]] } });
  });
  it("is an empty object without a usable signature", () => {
    expect(invocationExample({ inputs: "invalid" })).toBe("{}");
    expect(invocationExample(undefined)).toBe("{}");
  });
});
