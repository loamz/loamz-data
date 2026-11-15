import { describe, it, expect } from "vitest";
import {
  computeNodeLayers,
  computeGraphLayout,
  NODE_WIDTH,
  COL_GAP,
  PADDING_X,
} from "./components/lineage/LineageGraphLayout";
import {
  getMockLineage,
  getMockTableQuality,
  isMockEnabled,
  type LineageNode,
  type LineageEdge,
} from "./mocks/lineage";

describe("Lineage Graph Layout", () => {
  const centerId = "table-center";
  const nodes: LineageNode[] = [
    { id: "vol-up-2", kind: "volume", name: "raw_bucket", path: "s3.raw" },
    { id: "tbl-up-1", kind: "table", name: "stg_table", path: "stg.main" },
    { id: centerId, kind: "table", name: "center_table", path: "prod.main" },
    { id: "view-down-1", kind: "view", name: "active_view", path: "prod.views" },
    { id: "model-down-2", kind: "model", name: "pred_model", path: "ml.model" },
  ];

  const edges: LineageEdge[] = [
    {
      src: "vol-up-2",
      dst: "tbl-up-1",
      via: { kind: "job", id: "j1", name: "ingest_job", who: "ana" },
      last_ms: 1000,
      count: 2,
    },
    {
      src: "tbl-up-1",
      dst: centerId,
      via: { kind: "pipeline", id: "p1", name: "clean_pipeline", who: "ana" },
      last_ms: 2000,
      count: 5,
    },
    {
      src: centerId,
      dst: "view-down-1",
      via: { kind: "sql", id: "v1", name: "view_def", who: "ana" },
      last_ms: 3000,
      count: 1,
    },
    {
      src: "view-down-1",
      dst: "model-down-2",
      via: { kind: "pipeline", id: "p2", name: "train_pipeline", who: "ana" },
      last_ms: 4000,
      count: 3,
    },
  ];

  it("assigns topological layers correctly relative to center node", () => {
    const layers = computeNodeLayers(centerId, nodes, edges);

    expect(layers.get(centerId)).toBe(0);
    expect(layers.get("tbl-up-1")).toBe(-1);
    expect(layers.get("vol-up-2")).toBe(-2);
    expect(layers.get("view-down-1")).toBe(1);
    expect(layers.get("model-down-2")).toBe(2);
  });

  it("computes left-to-right 2D layout coordinates", () => {
    const layout = computeGraphLayout(centerId, nodes, edges);

    expect(layout.nodes).toHaveLength(5);
    expect(layout.edges).toHaveLength(4);

    const centerLayout = layout.nodes.find((n) => n.id === centerId);
    const up2Layout = layout.nodes.find((n) => n.id === "vol-up-2");
    const down2Layout = layout.nodes.find((n) => n.id === "model-down-2");

    expect(centerLayout).toBeDefined();
    expect(centerLayout?.isCenter).toBe(true);
    expect(up2Layout).toBeDefined();
    expect(down2Layout).toBeDefined();

    // vol-up-2 should be at the leftmost column (colIndex 0)
    expect(up2Layout?.colIndex).toBe(0);
    expect(up2Layout?.x).toBe(PADDING_X);

    // center table is at colIndex 2
    expect(centerLayout?.colIndex).toBe(2);
    expect(centerLayout?.x).toBe(PADDING_X + 2 * (NODE_WIDTH + COL_GAP));

    // model-down-2 is at colIndex 4
    expect(down2Layout?.colIndex).toBe(4);
    expect(down2Layout?.x).toBe(PADDING_X + 4 * (NODE_WIDTH + COL_GAP));

    // Upstream x < Center x < Downstream x
    expect(up2Layout!.x).toBeLessThan(centerLayout!.x);
    expect(centerLayout!.x).toBeLessThan(down2Layout!.x);
  });

  it("handles edge cubic bezier paths and midpoints", () => {
    const layout = computeGraphLayout(centerId, nodes, edges);

    for (const edge of layout.edges) {
      expect(edge.path).toMatch(/^M \d+(\.\d+)? \d+(\.\d+)? C/);
      expect(edge.midX).toBeGreaterThan(0);
      expect(edge.midY).toBeGreaterThan(0);
      expect(edge.srcNode).toBeDefined();
      expect(edge.dstNode).toBeDefined();
    }
  });

  it("handles empty nodes gracefully", () => {
    const layout = computeGraphLayout("none", [], []);
    expect(layout.nodes).toHaveLength(0);
    expect(layout.edges).toHaveLength(0);
    expect(layout.width).toBeGreaterThanOrEqual(400);
    expect(layout.height).toBeGreaterThanOrEqual(200);
  });

  it("omits edges with missing endpoints (hidden nodes simply absent)", () => {
    const brokenEdges: LineageEdge[] = [
      {
        src: centerId,
        dst: "secret-table-404",
        via: { kind: "pipeline", id: "p-secret", name: "secret_pipe" },
        last_ms: 1000,
        count: 1,
      },
    ];
    const layout = computeGraphLayout(centerId, [nodes[2]], brokenEdges);
    expect(layout.nodes).toHaveLength(1);
    expect(layout.edges).toHaveLength(0); // broken edge dropped
  });
});

describe("Mock Lineage & Quality", () => {
  it("generates mock lineage respecting depth and direction", () => {
    const upOnly = getMockLineage("tbl-trips", { direction: "up", depth: 1 });
    expect(upOnly.nodes.some((n) => n.id === "tbl-trips")).toBe(true);
    // Depth 1 upstream has direct sources (raw volume or stg table)
    expect(upOnly.edges.every((e) => e.dst === "tbl-trips")).toBe(true);

    const downOnly = getMockLineage("tbl-trips", { direction: "down", depth: 1 });
    expect(downOnly.edges.every((e) => e.src === "tbl-trips")).toBe(true);

    const fullBoth = getMockLineage("tbl-trips", { direction: "both", depth: 3 });
    expect(fullBoth.nodes.length).toBeGreaterThan(3);
    expect(fullBoth.edges.length).toBeGreaterThan(3);
  });

  it("generates mock table quality checks and history", () => {
    const quality = getMockTableQuality("tbl-trips");
    expect(quality.table_id).toBe("tbl-trips");
    expect(quality.checks.length).toBeGreaterThan(0);
    expect(quality.history.length).toBeGreaterThan(0);

    const checkWithFail = quality.checks.find((c) => c.step_id === "check_fare_outliers");
    expect(checkWithFail).toBeDefined();
    expect(checkWithFail?.on_fail).toBe("warn");
    expect(checkWithFail?.latest?.passed).toBe(false);

    const passingCheck = quality.checks.find((c) => c.step_id === "check_no_null_keys");
    expect(passingCheck).toBeDefined();
    expect(passingCheck?.latest?.passed).toBe(true);
  });

  it("isMockEnabled returns false when window is undefined or mock!=1", () => {
    expect(isMockEnabled()).toBe(false);
  });
});
