import { describe, expect, it } from "vitest";
import { mapRegistry } from "./model";

describe("MLflow response mappings", () => {
  it("maps aliases and prompt templates from model-version tags", () => {
    expect(mapRegistry(
      { registered_model: { aliases: [{ alias: "prod", version: 2 }] } },
      {
        model_versions: [
          { version: 2, status: "READY", creation_timestamp: 42, tags: [{ key: "mlflow.prompt.text", value: "Hello {{name}}" }] },
          { version: 1, tags: { "mlflow.prompt.text": "old" } },
        ],
      },
      true,
    )).toEqual({
      aliases: [{ alias: "prod", version: "2" }],
      versions: [
        { version: "2", status: "READY", createdAt: 42, template: "Hello {{name}}" },
        { version: "1", status: "Unknown", createdAt: 0, template: "old" },
      ],
    });
    expect(mapRegistry(
      { registered_model: { aliases: [] } },
      { model_versions: [{ version: 3, tags: [{ key: "mlflow.prompt.text", value: "private" }] }] },
      false,
    )).toEqual({
      aliases: [],
      versions: [{ version: "3", status: "Unknown", createdAt: 0, template: null }],
    });
  });
});
