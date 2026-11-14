import { describe, expect, it } from "vitest";
import { mapArtifacts, mapMetricHistory, mapRegistry, mapRuns, mapSpanTree, mapTraces } from "./model";

describe("MLflow response mappings", () => {
  it("maps runs and skips entries without a run id", () => {
    expect(mapRuns({
      runs: [
        {
          info: { run_id: "r1", run_name: "first", status: "FINISHED", start_time: 12, user_id: "ana" },
          data: {
            metrics: [{ key: "auc", value: 0.9 }],
            params: [{ key: "depth", value: "4" }],
            tags: [{ key: "team", value: "blue" }],
          },
        },
        { info: {}, data: {} },
      ],
    })).toEqual([{
      id: "r1",
      name: "first",
      status: "FINISHED",
      startedAt: 12,
      userId: "ana",
      metrics: { auc: 0.9 },
      params: { depth: "4" },
      tags: { team: "blue" },
    }]);
  });

  it("maps metric points and rejects incomplete values", () => {
    expect(mapMetricHistory({
      metrics: [
        { step: 1, value: 0.8, timestamp: 100 },
        { step: 2, value: "bad", timestamp: 200 },
      ],
    })).toEqual([{ step: 1, value: 0.8, timestamp: 100 }]);
  });

  it("maps files and directories without inventing file sizes", () => {
    expect(mapArtifacts({
      files: [
        { path: "notes", is_dir: true },
        { path: "metrics.json", is_dir: false, file_size: 12 },
      ],
    })).toEqual([
      { path: "notes", directory: true, size: null },
      { path: "metrics.json", directory: false, size: 12 },
    ]);
  });

  it("maps trace ids from either supported response shape and deduplicates them", () => {
    expect(mapTraces({
      traces: [
        { trace_id: "tr-1" },
        { trace_info: { trace_id: "tr-2" } },
        { trace_id: "tr-1" },
        {},
      ],
    })).toEqual([{ id: "tr-1" }, { id: "tr-2" }]);
  });

  it("builds a span tree while labeling absent content and breaking cycles", () => {
    const tree = mapSpanTree({
      spans: [
        { span_id: "root", name: "root", attributes: { "mlflow.spanInputs": "{\"q\":\"hello\"}" } },
        { span_id: "child", parent_id: "root", name: "child" },
        { span_id: "omitted", parent_id: "root", inputs: null, outputs: null },
        { span_id: "cycle-a", parent_id: "cycle-b" },
        { span_id: "cycle-b", parent_id: "cycle-a" },
      ],
    });
    expect(tree.map((span) => span.id)).toEqual(["root", "cycle-b"]);
    expect(tree[0].contentKept).toBe(true);
    expect(tree[0].children).toMatchObject([
      { id: "child", contentKept: false, children: [] },
      { id: "omitted", contentKept: false, children: [] },
    ]);
    expect(tree[1].children[0].id).toBe("cycle-a");
  });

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
